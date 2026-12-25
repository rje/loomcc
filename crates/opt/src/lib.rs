//! loomcc-opt: IR optimisation passes.
//!
//! Every pass keeps the IR interpreter's semantics; `tests` runs the IR test
//! programs with and without each pass.

pub mod bits;
pub mod bytes;
pub mod cfg;
pub mod choose;
pub mod copy;
pub mod count;
mod dce;
pub mod fold;
pub mod halves;
pub mod inline;
mod known;
pub mod late;
pub mod licm;
pub mod memory;
pub mod near;
pub mod range;
pub mod reuse;
pub mod sink;
pub mod split;
mod stores;
pub mod tables;
pub mod tailrec;
pub mod webs;
pub mod widen;

use loomcc_ir::*;

#[derive(Clone, Debug)]
pub struct Options {
    pub level: u8,
    /// Small code before fast code (-Os).
    pub small: bool,
    pub inline: bool,
    /// Functions nothing may be inlined into (the driver's retry for a
    /// function whose code overflowed a ROM bank).
    pub no_inline_into: std::collections::HashSet<String>,
    /// The names that code outside the program uses; None: any may be.
    pub public: Option<std::collections::HashSet<String>>,
    /// Check the IR after every pass (LOOMCC_CHECK_IR in the driver).
    pub check: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options { level: 2, small: false, inline: true, no_inline_into: Default::default(), public: None, check: cfg!(debug_assertions) || cfg!(test) }
    }
}

/// Functions on a cycle of the call graph: direct calls, and calls through
/// pointers to any function whose address is taken (the back end gives
/// these frames on the hardware stack, whose prologue masks byte
/// parameters).
pub fn recursive_functions(m: &Module) -> std::collections::HashSet<String> {
    use std::collections::HashMap;
    let index: HashMap<&str, usize> = m.funcs.iter().enumerate().map(|(i, f)| (f.name.as_str(), i)).collect();
    let taken: Vec<usize> = m.funcs.iter().enumerate().filter(|(_, f)| f.address_taken).map(|(i, _)| i).collect();
    let succ: Vec<Vec<usize>> = m
        .funcs
        .iter()
        .map(|f| {
            let mut v = Vec::new();
            for b in &f.blocks {
                for i in &b.insts {
                    match i {
                        Inst::Call { callee: Callee::Direct(c), .. } => v.extend(index.get(c.as_str()).copied()),
                        Inst::Call { callee: Callee::Indirect(_), .. } => v.extend(taken.iter().copied()),
                        _ => {}
                    }
                }
            }
            v.sort_unstable();
            v.dedup();
            v
        })
        .collect();
    let mut out = std::collections::HashSet::new();
    for start in 0..m.funcs.len() {
        // Does `start` reach itself?
        let mut seen = vec![false; m.funcs.len()];
        let mut stack = succ[start].clone();
        while let Some(v) = stack.pop() {
            if v == start {
                out.insert(m.funcs[start].name.clone());
                break;
            }
            if !std::mem::replace(&mut seen[v], true) {
                stack.extend(succ[v].iter().copied());
            }
        }
    }
    out
}

/// Checks a function between passes (`Options::check`).
struct Checks {
    on: bool,
    /// Every register is set before it is read; no pass may change that.
    set: bool,
}

impl Checks {
    fn new(f: &Func, on: bool) -> Checks {
        Checks { on, set: on && verify::unset_reads(f).is_empty() }
    }

    /// Stops the compiler at the pass that broke `f`.
    fn after(&self, f: &Func, pass: &str) {
        if !self.on {
            return;
        }
        let unset = if self.set { verify::unset_reads(f) } else { vec![] };
        let result = verify::verify_func(f).and_then(|()| match unset.first() {
            Some(r) => Err(format!("{}: register %{} may be read before it is set", f.name, r.0)),
            None => Ok(()),
        });
        if let Err(e) = result {
            panic!("internal IR error after {pass}: {e}\n{}", print_func(f));
        }
    }
}

/// Per-function pipeline, iterated to a fixed point (bounded).
pub fn optimize_func(f: &mut Func, level: u8) {
    optimize_func_ext(f, level, false, false, &Default::default())
}

/// `recursive`: the function is on a call-graph cycle (see
/// `recursive_functions`). `check`: see `Options`.
pub fn optimize_func_ext(f: &mut Func, level: u8, recursive: bool, check: bool, globals: &memory::Globals) {
    if level == 0 {
        cfg::remove_unreachable(f);
        return;
    }
    let checks = Checks::new(f, check);
    checks.after(f, "lowering or inlining");
    macro_rules! pass {
        ($name:ident :: $pass:ident) => {
            pass!($name::$pass())
        };
        ($name:ident :: $pass:ident ( $($arg:expr),* )) => {{
            let r = $name::$pass(f $(, $arg)*);
            checks.after(f, concat!(stringify!($name), "::", stringify!($pass)));
            r
        }};
    }
    if level >= 2 {
        pass!(split::split_slots);
        pass!(split::copy_by_words);
    }
    for round in 0..4 {
        // Values are reused when the loops have their final form: the passes
        // for them look for a counter's widening next to its use.
        if round > 0 {
            if level < 2 || !pass!(reuse::reuse_values(globals)) {
                break;
            }
            pass!(copy::propagate);
            pass!(copy::retarget_defs);
            pass!(dce::dce);
        }
        for _ in 0..6 {
            let before = f.clone();
            pass!(tailrec::eliminate);
            if level >= 2 {
                // Before the branches after a choice join its own.
                pass!(choose::choose);
            }
            pass!(cfg::simplify);
            if level >= 2 && pass!(choose::choose) {
                pass!(cfg::simplify);
            }
            if level >= 2 {
                pass!(webs::split_webs);
            }
            pass!(fold::fold);
            pass!(fold::addresses);
            if level >= 2 {
                pass!(bits::simplify);
                pass!(bits::narrow_words);
                pass!(halves::words_of_longs);
                pass!(known::use_branches);
                pass!(bits::fields);
                pass!(bits::registers);
            }
            pass!(copy::propagate);
            pass!(copy::retarget_defs);
            pass!(copy::propagate_local);
            pass!(copy::retarget_defs);
            if level >= 2 {
                pass!(copy::step_after_use);
            }
            if level >= 2 && (pass!(bytes::narrow_arithmetic) | pass!(bytes::widen_counters)) {
                pass!(copy::propagate);
                pass!(copy::retarget_defs);
                pass!(dce::dce);
            }
            if level >= 2 && pass!(widen::widen_and_scale(recursive)) {
                pass!(copy::propagate);
                pass!(copy::retarget_defs);
            }
            if level >= 2 {
                pass!(widen::scale_once);
                pass!(widen::narrow_compares);
            }
            pass!(range::refold_signed_indexes);
            if level >= 2 {
                while pass!(range::index_objects) {}
            }
            pass!(range::unsign_compares);
            pass!(dce::dce);
            if level >= 2 {
                pass!(late::offsets_in_place);
                pass!(licm::hoist_invariants(globals));
                pass!(licm::walk_rows);
                pass!(licm::strength_reduce);
                pass!(count::compare_multiples);
                pass!(count::simplify_counters);
                pass!(dce::unseen);
            }
            if level >= 2 {
                // (An inlined function's result had been behind a pointer.)
                pass!(split::split_slots);
            }
            pass!(cfg::simplify);
            if *f == before {
                break;
            }
        }
    }
}

pub fn optimize_module(m: &mut Module, opts: &Options) {
    let globals = memory::Globals::of(m);
    let recursive = recursive_functions(m);
    for f in &mut m.funcs {
        let r = recursive.contains(&f.name);
        optimize_func_ext(f, opts.level, r, opts.check, &globals);
    }
    let globals = if opts.level >= 2 {
        tables::constant_arrays(m);
        m.funcs.iter_mut().for_each(stores::cleared_first);
        memory::Globals::of(m)
    } else {
        globals
    };
    if opts.level >= 2 && opts.inline {
        inline::inline_module(m, &opts.no_inline_into, opts.small);
        near::shorten_pointers(m, &|n| opts.public.as_ref().is_none_or(|p| p.contains(n)));
        let recursive = recursive_functions(m);
        for f in &mut m.funcs {
            let r = recursive.contains(&f.name);
            optimize_func_ext(f, opts.level, r, opts.check, &globals);
        }
    }
    if opts.level >= 1 {
        inline::remove_dead(m, opts.public.as_ref());
    }
    if opts.level >= 2 {
        late::finish(m, opts.small, opts.check);
    }
}

#[cfg(test)]
mod tests;

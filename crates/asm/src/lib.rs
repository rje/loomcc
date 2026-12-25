//! An assembler and linker for the SNES.
//!
//! It reads the WLA-DX syntax that loomcc writes and that PVSnesLib and its
//! projects are written in: sections, RAM sections, macros, conditions,
//! repeats, structures, included files and data. Not all of WLA-DX: what is
//! not known is an error.
//!
//! [`Assembler`] turns source files into one [`Object`] each: sections of
//! bytes with places to fill in ([`Fixup`]). [`link`](link::link) gives each
//! section an address and fills them in.

mod assemble;
pub mod expr;
pub mod link;
pub mod op;

pub use assemble::{Assembler, Files};
pub use link::{link, Rom};

use expr::Expr;
use std::collections::HashMap;
use std::rc::Rc;

/// A place in a source file.
#[derive(Clone, Debug, PartialEq)]
pub struct At {
    pub file: Rc<str>,
    pub line: u32,
}

#[derive(Clone, Debug)]
pub struct Error {
    pub at: Option<At>,
    pub text: String,
    /// The section it is about, for errors of the linker.
    pub section: Option<String>,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        if let Some(at) = &self.at {
            write!(f, "{}:{}: ", at.file, at.line)?;
        }
        write!(f, "error: {}", self.text)
    }
}

/// Where a section may go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// In the ROM: anywhere at all; anywhere in its bank; there, from its
    /// address on; exactly at its address.
    SuperFree,
    Free,
    SemiFree,
    Force,
    /// Variables: no bytes in the ROM.
    Ram,
}

#[derive(Clone, Debug)]
pub struct Section {
    pub name: String,
    pub kind: Kind,
    pub bank: u32,
    pub slot: Option<u32>,
    /// The first address allowed (or the address), as an offset in the slot.
    pub org: u32,
    /// `org` is an address, not an offset.
    pub absolute: bool,
    pub fixed: bool,
    pub align: u32,
    pub priority: i32,
    /// Stays even if nothing names it.
    pub keep: bool,
    pub append_to: Option<String>,
    /// Added to the bank in addresses: $80 for fast ROM.
    pub base: u32,
    pub bytes: Vec<u8>,
    /// In bytes, for variables too.
    pub size: u32,
    pub labels: Vec<(String, u32)>,
    /// Labels only seen in this section.
    pub locals: HashMap<String, u32>,
    pub fixups: Vec<Fixup>,
    /// Where each instruction begins.
    pub instructions: Vec<u32>,
    pub at: At,
}

/// A value to be written once addresses are known.
#[derive(Clone, Debug)]
pub struct Fixup {
    pub offset: u32,
    pub kind: Field,
    pub expr: Expr,
    pub at: At,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Byte,
    Word,
    Long,
    /// From the end of the field, in the same bank.
    Rel8,
    Rel16,
}

impl Field {
    pub fn size(self) -> u32 {
        match self {
            Field::Byte | Field::Rel8 => 1,
            Field::Word | Field::Rel16 => 2,
            Field::Long => 3,
        }
    }
}

/// The memory map: where slots are, and how much of the ROM goes in one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Map {
    /// Address and size.
    pub slots: Vec<Option<(u32, u32)>>,
    pub default_slot: u32,
    pub bank_size: u32,
    pub banks: u32,
}

/// The header at $FFB0 and the vectors at $FFE4 and $FFF4.
#[derive(Clone, Debug, Default)]
pub struct Header {
    /// Address in the bank and byte.
    pub bytes: Vec<(u32, u8)>,
    /// Address in the bank and the handler.
    pub vectors: Vec<(u32, Expr, At)>,
    pub hirom: bool,
}

/// An assembled file.
#[derive(Clone, Debug, Default)]
pub struct Object {
    pub sections: Vec<Section>,
    pub map: Option<Map>,
    pub header: Header,
    /// Names for values that are not known before linking.
    pub defines: HashMap<String, Expr>,
    pub functions: HashMap<String, (Vec<String>, Expr)>,
    /// What unused parts of the ROM hold.
    pub fill: u8,
}

/// The usual checksum of a file (that of ZIP, PNG and wlalink's symbol files).
pub fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0, |c, &b| (0..8).fold(c ^ b as u32, |c, _| if c & 1 != 0 { c >> 1 ^ 0xedb8_8320 } else { c >> 1 }))
}

ROMNAME := siegegrid
ROMTITLE := SIEGEGRID
FASTROM := 1
export ROMNAME ROMTITLE FASTROM
CFLAGS += -I$(CURDIR)/src -I$(CURDIR)/src/kit
# Before the rules look for .asm files.
$(info $(shell python3 src/kit/art.py art.txt src))
RULES ?= $(PVSNESLIB_HOME)/devkitsnes/snes_rules
include $(RULES)

all: $(ROMNAME).sfc
clean: cleanBuildRes cleanRom

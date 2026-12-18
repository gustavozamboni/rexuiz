# Rexuiz server in Rust

A Rexuiz server that runs the game's own server code: the QuakeC compiled
into `progs.dat` (in `rexuiz.pk3`, from `1vs1/qcsrc/server`). Every mode
and rule stays Rexuiz's, and a new `progs.dat` from upstream is picked up
as it is. The server speaks DarkPlaces' protocol, so both clients can
join it: the official Rexuiz client and the Rust viewer.

Both directions stay supported: the Rust viewer keeps playing on Rexuiz's
own servers, and the official client on this one. Things only the Rust
client and server do together will be keyed on the client's name and
build (`cmd clientversion rexuiz-rs-bN`).

## Steps

1. **Virtual machine** (done): `progs.rs` reads `progs.dat` and
   `vm.rs` runs its functions.
2. **World:** the engine's built-in functions (`svvm_cmds.c`,
   `prvm_cmds.c`), entities, traces on `rust-assets`' collision, and
   movement (`sv_phys.c`). A map and its entities spawn and run, with
   bots.
3. **Network:** connection and sign-on, entity updates, CSQC entities,
   sounds and stats (`sv_main.c`, `sv_send.c`). The Rust viewer joins.
4. **Players:** input and movement (`sv_user.c`). The official client
   joins too.
5. **Hosting:** the viewer's Create tab starts this server, Rexuiz's own
   kept as a fallback.
6. **Rust client and server together:** extras for clients named
   `rexuiz-rs`.

## The virtual machine

`Progs::parse` reads version 6, the format of Rexuiz's `progs.dat`
(CRC 5927: 204,966 statements, 4,099 functions, 180 built-ins). It checks
what DarkPlacesRM checks when loading: the tables' bounds, the operands'
global slots and the jumps' targets. Rexuiz's code uses only the 66
classic opcodes, so the FTE and DarkPlaces extensions are refused.

`Vm` follows DarkPlacesRM's `prvm_execprogram.h`:

- **Values:** every slot is 32 bits, read as a float, or as an integer
  for an entity number, a field offset, a function index or a string.
- **Truth:** a value is true when its bits other than the sign are not
  all zero, so `-0.0` is false (`FLOAT_IS_TRUE_FOR_INT`).
- **Calls:** a call saves the callee's locals and copies the arguments
  into them. The return value always takes 3 slots.
- **Pointers:** `ADDRESS` gives `entity * entity_fields + field`, and
  `STOREP_*` writes there. Writing into the world entity is allowed with
  a warning (`Vm::warnings`).
- **Strings:** bytes, not UTF-8, as Quake's font has its own characters
  past 127. A string value is either a constant from the file, a
  temporary string that lives until the outermost run returns
  (`Vm::temp_string`), or an engine string kept until it is freed
  (`Vm::alloc_string`, for `strzone`). The engine's values start at
  `0x40000000` (`PRVM_KNOWNSTRINGBASE`).
- **Errors:** division by zero gives 0, as DarkPlacesRM does without
  `developer`. A runaway loop (10,000,000 jumps), an entity or field out
  of range, a null call or a stack overflow stops the run. The error
  carries the QuakeC call stack, and the VM can run again afterwards.
- **Engine fields and globals:** those the engine needs and the program
  lacks are added after the program's own, as `PRVM_Prog_Load` adds them.

Built-in functions are a `Builtins` implementation, called by number.
They read their arguments with `Vm::parm*` and answer with
`Vm::set_return*`.

## Tests

`cargo test -p rexuiz-server` runs hand-assembled programs:
- recursion keeping each call's locals;
- built-ins with their arguments and strings;
- entity fields through addresses;
- errors, then a run again;
- `OP_STATE`;
- engine strings.

`cargo test -p rexuiz-server -- --ignored` also loads Rexuiz's
`progs.dat` from `~/Rexuiz/data`. It checks the functions the engine
calls, then runs every function that calls no other one.

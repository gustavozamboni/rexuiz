# Licensing and credits

## Our code

The Rust code (`rust-assets/`, `rust-game/`, `rust-server/`,
`rust-viewer/` and `rust-android/`) is free software: you can
redistribute it and/or modify it under the terms of the GNU General
Public License as published by the Free Software Foundation, either
version 2 of the License, or (at your option) any later version.

It is distributed in the hope that it will be useful, but WITHOUT ANY
WARRANTY; without even the implied warranty of MERCHANTABILITY or
FITNESS FOR A PARTICULAR PURPOSE. See the License for more details.

`COPYING` is version 2 of the License, `COPYING.GPL-3` version 3.

## Why this licence

The Rust code is ported from two works, so their licence applies to it:

- **DarkPlacesRM**, a fork of the DarkPlaces engine, itself based on id
  Software's Quake. Its source headers say "either version 2 of the
  License, or (at your option) any later version".
- **The game's QuakeC** (`1vs1/`), which descends from RocketMinsta and
  Nexuiz. Rexuiz ships with the text of the GPL version 2 (`gpl.txt`),
  but we found no statement in the QuakeC itself that names a version.
  Section 9 of the GPL version 2 lets the recipient choose any version
  when the program specifies none. Its warpzone library is under the MIT
  licence or the GPL version 2 or later (`1vs1/warpzonelib_COPYING`).

## Built programs

The server and the viewer include Rust libraries under other licences.
Some are under the Apache License 2.0 alone, which is compatible with
version 3 of the GPL but not with version 2. So the built programs are
distributed under the GPL **version 3 or later**. The viewer's packages
carry every library's licence in `THIRD-PARTY.txt`
(`rust-viewer/packaging/licenses.py`).

Whoever distributes a built program must also offer its complete source,
including the generated rules' source when it has them.

## Not covered here

- The submodules (`1vs1`, `DarkPlacesRM`, `rexdlc`, `gmqcc`,
  `flrexuizlauncher`) and the upstream build files keep their own terms.
- The game data (maps, models, textures, sounds) and the maps downloaded
  from servers have their own authors and licences.

## Credits

- id Software: Quake
- Forest Hale and the DarkPlaces contributors: DarkPlaces
- Alientrap and the Nexuiz contributors: Nexuiz
- The RocketMinsta team: RocketMinsta and DarkPlacesRM
- kasymovga and the Rexuiz contributors: Rexuiz
  (`rexuiz.pk3/rexuiz-credits.txt`)
- Rudolf Polzer: the warpzone library
- The contributors to the Rust port: see `git log`

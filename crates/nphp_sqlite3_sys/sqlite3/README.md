# SQLite 3.54.1

`sqlite3.c`, `sqlite3.h` and `sqlite3ext.h` are the files of the SQLite
3.54.1 amalgamation, unchanged:

- source: <https://sqlite.org/2026/sqlite-amalgamation-3540100.zip>
- size: 2,990,966 bytes
- SHA3-256 (as published on <https://sqlite.org/download.html>):
  `92281c86e2957f9b9305890f9ac04204caa7b677cc868dc326d942689df28e30`

SQLite is in the public domain: "The author disclaims copyright to this
source code" (the header of `sqlite3.c`); see
<https://sqlite.org/copyright.html>.

To update, download a newer amalgamation from
<https://sqlite.org/download.html>, check it against the SHA3-256 the page
publishes, replace these three files, and change the version here, in
`../Cargo.toml` and in `../src/lib.rs`.

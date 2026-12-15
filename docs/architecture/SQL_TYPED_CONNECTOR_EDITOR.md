# Typed connector SQL editor

Refs #42 #80. Reuses existing role guard, native single SELECT parser, attached catalog routing and typed Arrow grid. Adds a bounded typed preview IPC for the trusted editor; duplicate columns, exact numeric strings and null/empty remain positional. Existing legacy browse/import API unchanged. No arbitrary untrusted route, native dialect translation, or persisted bound parameters. Tests exercise exact bigint and statement denial. CI required.

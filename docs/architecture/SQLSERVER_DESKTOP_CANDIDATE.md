# Native SQL Server desktop candidate

Stacked on #55 (typed preview and credential-bound profile). Reuses Microsoft pinned driver 597d2932c8fdabd8bac153feadd012d6180d2bf9 and the real desktop crate/TypedSqlResult/ConnectionManager. No production manifest or lock change until a resolved desktop lock is reviewed. CI stages the candidate into the checkout, resolves dependencies once, archives the exact candidate manifest and lock, and compiles/tests with --locked. The existing upstream lock artifact 16884278137 was downloaded and inspected: SHA256 9f9151c0f68aa99e8bfc3fb3bfda5f49d370015af94559af85bf636cea9dcabb, 405 packages, mssql-rs/tds 0.6.0; it is not the desktop lock. Real SQL Server image now pinned to the previously verified digest. Live candidate test uses a newly created SELECT-only login, existing credential fake, role simulation deny, default TLS failure on untrusted certificate, test-only trust exception, actual catalog discovery, bounded typed preview and write denial. Metadata maps supported native types to diagnostic Arrow-equivalent descriptions; unsupported temporal, money, spatial and other types fail closed. No general SQL endpoint, no import/DirectQuery, no production activation, no approved CA positive test or Windows native dependency qualification yet. Reconciliation with #55 and #48 required. CI pending.


Qualified exact head 92bf9ae4ccda539e87e47c2f0b57d4f52b5bf585: CI 49555578212 and native run 49555576990 success; live catalog/typed preview, keyring test, role denial, untrusted TLS rejection, SELECT-only identity passed. Retrieved artifact 16887503415 and parsed actual staged desktop lock: 718 packages, SHA256 a0752740d853ecad070a8eb2d5d849bb75d1d30edb27d610fcdbf8557277e222, both mssql-rs and mssql-tds 0.6.0 at reviewed immutable Git revision. Archive is time-limited, not committed production lock. Reconciled #57; combined qualification required. Production activation and CA-positive/Windows validation still open.


Follow-up staged end-to-end candidate adds anonymous Arrow IPC staging and exact artifact lock verification; see SQLSERVER_ARROW_E2E.md.

Canonical promotion candidate: see SQLSERVER_CANONICAL_PROMOTION.md.

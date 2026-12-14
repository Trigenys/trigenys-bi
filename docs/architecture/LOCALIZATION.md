# French / XAF localization increment

- Add fr-FR to the existing VetroBI i18n dictionary (all 279 strings in the central English dictionary translated, placeholders checked during construction).
- Add XAF to the existing currency settings and formatter. XAF uses zero fractional digits in the named Currency format. Currency selection changes display only, never converts data or changes DAX calculations.
- Preserve existing locales, currency choices, and fresh-install defaults during this increment. Users can select French and XAF independently.
- Existing hardcoded Portuguese labels (including welcome screen and parts of Power Query) and Rust-side FORMAT locale behavior require a separate inventory and localization; do not claim full application translation or end-to-end formatting parity.
- Regression tests cover dictionary structure, named currency, zero value, grouping, date and boolean labels. CI evidence pending.

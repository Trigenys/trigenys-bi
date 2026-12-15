# MetricCraft observed-value reuse

Upstream UCSLabs/metriccraft, revision 46fd30d55b11d1ae14d7b817618ec4ea8d7158c5. The upstream parity documentation states its data is synthetic and observations are black-box results from Power BI Desktop. We reuse the eligible original fixtures and expected values under MIT; the license is preserved at docs/licenses/MetricCraft-MIT.txt.

Three observed cases (0030 DISTINCTCOUNT/case, 0031 CALCULATE/filter context, 0034 DIVIDE/BLANK) are adapted into 28 scalar tests in the existing VetroBI corpus. Source URLs and version/culture/date are retained per case. ROW projection is not a full query equivalence claim. Decimal/whole input columns map to the existing VetroBI number fixture type; type-sensitive differences must be investigated, not dismissed.

Run with existing cargo test --locked --test dax_corpus and optionally DAX_CORPUS_ONLY=metriccraft. The existing ratchet protects upstream baseline, and the added Linux CI summary reports total/pass/fail for the new cases. These are characterization cases: no new passing baseline entries yet. Review failures, qualify and promote explicitly. Never change expected observed values to make the engine green.

Remaining: extend observed cases, query-level parity, M shaping, full type mapping and visual parity. No second frontend or engine imported.

# Native background rectangles (first scoped shape support)

Refs #30 #35 #36. This increment uses the existing PBIR parser, PbiVisualMeta, project Visual model, report canvas and PBIP writer. Accept only integer geometry, z=0, opaque hexadecimal solid fill, disabled outline and container chrome, no data bindings/filter/group or rotation. Unsupported shapes, including Acme's arrow, remain explicit omissions. No new parser, chart library, or executable.

Dedicated non-data canvas path does not mount DataVisualCard or its query hooks. Preserve original ID, width/height (without chart min-height clamp), fill and background layer. Existing project visual persistence carries these ordinary fields. PBIP export writes a real shape with z=0 and validates supported properties before file writes; no fallback to chart. Test target: 80/81 native Acme visual records, not pixel or DAX parity. Unit and frontend component tests, plus existing real fixture qualification. No claim until CI succeeds.

Limitations: first background-only rectangle, no arbitrary source stacking, drag/resize affordances or new shape creation tool; mobile layout and actual GUI/save/reopen/export in Power BI remain unqualified. Existing chart export behavior and legacy PBIX shape support are unchanged. No distribution or customer data.

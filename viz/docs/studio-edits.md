# Studio field editing

The Studio Edit panel is driven by the compiler's `fields(source, name)` result. Each field supplies its own group, label, control type, current value, choices, hint, and hash. The UI does not infer chart syntax. It offers text, number, expression, and choice controls, and includes linked view and summary fields whenever the compiler exposes them.

Changed fields are sent as `{id, hash, value}` proposals. Preview stages the compiler-checked plot and shows the before and after changes and execution timings. Apply installs the staged proposal, and Discard restores the accepted plot. The patch export contains the current field edits and a base revision editable in the panel, defaulting to `1`. Groups are keyboard-operable disclosures, form controls have accessible labels, and diagnostics remain inline so a failed proposal can be corrected.

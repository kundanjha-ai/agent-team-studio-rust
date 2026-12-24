# Reference documents

Agents read this index before creating any document, then open the closest match.
To add a reference: drop the file in the right folder and add one row below. No agent changes needed.

- `templates/` — fill-in structures to follow section by section
- `examples/` — past documents to match in tone, depth and layout (copy style, never the personal data in them)
- `standards/` — rules every document must obey (SOPs, policies, brand/style guide, legal wording)

| File | Document type | Take from it | Used by |
|---|---|---|---|
| templates/<file> | <e.g. Job description> | <structure / headings / mandatory fields> | <agent-name> |
| examples/<file> | <e.g. Daily utility report, 2026-11-14> | <tone, length, KPI table layout> | <agent-name> |
| standards/<file> | <e.g. Company style guide> | <fonts, terminology, sign-off, logo use> | all document agents |

Agents must not edit files in this folder. Proposed new templates go to `drafts/` for the owner to approve.

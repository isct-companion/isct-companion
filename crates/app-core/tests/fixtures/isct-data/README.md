# Isct-Data fixtures

Byte-preserving copies of public Isct-Data files at commit `59782e0` of
`isct-companion/Isct-Data` `main`, at the same paths the repository uses:
the index (with `index.sha256`), the study guides of format 2
(`departments-v2/`), the subject registry (`subjects/v1/`) and two of the 2026
course files (`courses/2026/`). The other files the index lists are not
copied; tests read only these.

They exist only for Core's tests of the subject registry, the study guide of
format 2 and the course catalog. Never edit them: when refreshing, copy the
files from one Isct-Data commit together and update the commit above and every
assertion the new data changes.

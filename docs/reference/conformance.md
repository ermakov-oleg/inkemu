# Conformance

How inkemu is checked against the official API contract, and what the checks do not cover yet.

`tests/conformance/` holds one small Lua app plus JSON expectations per rule of the official API contract.
`uv run python tools/conformance.py [SECTION ...]` runs them and `uv run pytest -q tests/test_conformance.py` does the
same under pytest. Every check passes; `tests/conformance/GAPS.md` lists the rules each section pins and what no check
covers yet, and `tests/conformance/pending.json` (empty) would hold a check that is known to fail. Places where inkemu
follows a measured reader instead of the contract are in [`spec/deviations.md`](deviations.md).
`uv run python tools/spec_sync.py` compares the contract with the lock in `spec/contract.lock` (the lock keeps only
hashes, no contract text).

The rest of this page is `tests/conformance/GAPS.md`, "Core gaps against API 2.33".

--8<-- "tests/conformance/GAPS.md:2:"

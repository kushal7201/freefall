"""The Windows client knows every name in the brain's table of web sites.

The brain sends `open "YouTube"` first and the address only on
`open_not_found`. So for these names the client must not settle for an app
that merely has the word in its name (YouTube Music, GitHub Desktop): it
keeps the same names in `SITES` (clients/windows/src/apps.rs).
"""

import re
from pathlib import Path

from freefall import sites

APPS = Path(__file__).resolve().parents[1] / "clients/windows/src/apps.rs"


def test_the_client_has_every_site_name():
    table = re.search(r'const SITES: &str = "(.*?)";', APPS.read_text(encoding="utf-8"), re.S)
    assert table, "SITES moved out of clients/windows/src/apps.rs"
    known = {sites._key(name) for name in re.split("[;,]", table[1])}
    missing = set(sites._SITES) - known
    assert not missing, f"add to SITES in {APPS.name}: {sorted(missing)}"

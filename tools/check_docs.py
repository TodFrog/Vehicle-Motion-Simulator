"""Check the relative links of all Markdown files, and that the manuals in the Windows kit link only to files of the kit."""
import subprocess
import sys

from check_kit import PAYLOAD, local_links
from common import ROOT


def main():
    listed = subprocess.run(["git", "ls-files", "-co", "--exclude-standard", "*.md"], cwd=ROOT,
                            capture_output=True, text=True, encoding="utf-8", check=True).stdout.split("\n")
    count, errors = 0, []
    for source in filter(None, listed):
        for href, dest in local_links(source, (ROOT / source).read_text(encoding="utf-8-sig")):
            count += 1
            if not (ROOT / dest).exists():
                errors.append(f"{source}: {href} does not exist")
            elif source in PAYLOAD and not any(f == dest or f.startswith(dest + "/") for f in PAYLOAD):
                errors.append(f"{source}: {href} is not in the Windows kit, see DOCS in package_windows.py")
    print(*errors, f"{count} links, {len(errors)} wrong", sep="\n")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())

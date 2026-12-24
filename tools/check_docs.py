"""Check the relative links of all Markdown files, that the manuals in the Windows kit link only to files of the
kit, and that the files and names in the developer guide still exist."""
import re
import subprocess
import sys

from check_kit import PAYLOAD, local_links
from common import ROOT

GUIDE = "docs/developing.md"
CODE = (".rs", ".wgsl", ".py", ".m", ".toml")
EXAMPLES = {"name.rs", "name/", "name/mod.rs"}


def missing_names(files):
    """Paths and identifiers in backticks in the guide that no file has. A path may leave out its first folders."""
    text = re.sub(r"```.*?```", "", (ROOT / GUIDE).read_text(encoding="utf-8"), flags=re.S)
    places = {f"/{file}" for file in files}
    folders = {place[:i + 1] for place in places for i, letter in enumerate(place) if letter == "/"}
    words = set()
    for file in files:
        if file.endswith(CODE):
            words.update(re.findall(r"\w+", (ROOT / file).read_text(encoding="utf-8-sig")))
    for name in sorted(set(re.findall(r"`([^`\n]+)`", text)) - EXAMPLES):
        if re.fullmatch(r"[\w./-]+(/|\.(rs|wgsl|py|m|md))", name):
            found = any(place.endswith(f"/{name}") for place in (folders if name.endswith("/") else places))
        elif re.fullmatch(r"\w+(::\w+)*!?", name):
            found = words.issuperset(re.findall(r"\w+", name))
        else:
            continue
        if not found:
            yield name


def main():
    files = [file for file in subprocess.run(
        ["git", "ls-files", "-co", "--exclude-standard"], cwd=ROOT, capture_output=True, text=True,
        encoding="utf-8", check=True).stdout.split("\n") if file and (ROOT / file).is_file()]
    count, errors = 0, [f"{GUIDE}: `{name}` does not exist" for name in missing_names(files)]
    for source in (file for file in files if file.endswith(".md")):
        for href, dest in local_links(source, (ROOT / source).read_text(encoding="utf-8-sig")):
            count += 1
            if not (ROOT / dest).exists():
                errors.append(f"{source}: {href} does not exist")
            elif source in PAYLOAD and not any(f == dest or f.startswith(dest + "/") for f in PAYLOAD):
                errors.append(f"{source}: {href} is not in the Windows kit, see DOCS in package_windows.py")
    print(*errors, f"{count} links, {len(errors)} errors", sep="\n")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())

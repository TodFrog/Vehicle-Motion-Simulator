"""Package only this workspace's Windows x64 Rust FMU. Run after cargo build --release -p vms-fmi2."""
import argparse
from hashlib import sha256
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo
import struct
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=ROOT / "dist/vms-quarter-win64.fmu")
    args = parser.parse_args()
    xml = (ROOT / "crates/vms-fmi2/modelDescription.xml").read_bytes()
    descriptor = ET.fromstring(xml)
    identifier = descriptor.find("CoSimulation").attrib["modelIdentifier"]
    if identifier != "vms_fmi2" or descriptor.attrib["fmiVersion"] != "2.0":
        raise ValueError("unexpected modelDescription.xml")
    dll = (ROOT / f"target/release/{identifier}.dll").read_bytes()
    header = struct.unpack_from("<I", dll, 0x3C)[0]
    if dll[header:header+6] != b"PE\0\0\x64\x86":
        raise ValueError("the library must be a Windows x64 DLL")
    args.out.parent.mkdir(exist_ok=True, parents=True)
    with ZipFile(args.out, "x", compression=ZIP_DEFLATED) as archive:
        for name, content in (("modelDescription.xml", xml), (f"binaries/win64/{identifier}.dll", dll)):
            archive.writestr(ZipInfo(name), content, compress_type=ZIP_DEFLATED)
    print(f"{args.out}  SHA256={sha256(args.out.read_bytes()).hexdigest()}")


if __name__ == "__main__":
    main()

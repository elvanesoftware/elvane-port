"""Regenerates the fixtures used by the ipa tests."""
import plistlib, zipfile, pathlib
out = pathlib.Path(__file__).resolve().parent.parent / "src-tauri" / "tests" / "fixtures"
out.mkdir(parents=True, exist_ok=True)
info = plistlib.dumps({"CFBundleIdentifier": "com.example.tiny", "CFBundleDisplayName": "Tiny", "CFBundleShortVersionString": "1.0"})
with zipfile.ZipFile(out / "tiny.ipa", "w", zipfile.ZIP_DEFLATED) as z:
    z.writestr("Payload/Tiny.app/Info.plist", info)
with zipfile.ZipFile(out / "not-an-ipa.zip", "w", zipfile.ZIP_DEFLATED) as z:
    z.writestr("readme.txt", "just a zip")

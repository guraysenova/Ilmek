"""Build an optional, static project page. No network access or publishing."""
import argparse
from html import escape
import json
from pathlib import Path
import re
import shutil
from urllib.parse import urlsplit

ROOT = Path(__file__).resolve().parents[1]
REPO = "https://github.com/guraysenova/Ilmek"
RAW = "https://raw.githubusercontent.com/guraysenova/Ilmek/main/"


def build(dest, base):
    url = urlsplit(base)
    if url.scheme != "https" or not url.hostname or url.username or url.query or url.fragment:
        raise ValueError("Use an HTTPS site root with no query, credentials or fragment")
    base = base.rstrip("/") + "/"
    dest.mkdir(exist_ok=True, parents=True)
    meta = json.loads((ROOT / ".github/repository.json").read_text())
    for asset in ("assets/ilmek.png", "assets/ilmek.svg", "docs/images/workspace.png"):
        shutil.copyfile(ROOT / asset, dest / Path(asset).name)
    data = {
        "@context": "https://schema.org", "@type": "SoftwareSourceCode",
        "name": "Ilmek", "description": meta["description"], "url": base,
        "codeRepository": REPO, "programmingLanguage": "Rust",
        "runtimePlatform": ["macOS", "Windows", "Linux"], "keywords": meta["topics"],
        "license": REPO + "/blob/main/LICENSE", "image": base + "workspace.png",
    }
    html = (ROOT / "site/index.html").read_text()
    html = html.replace("{{LOOP}}", (ROOT / "assets/loop.svg").read_text().strip())
    for tag, value in {"BASE": base, "REPO": REPO, "DESCRIPTION": meta["description"]}.items():
        html = html.replace("{{" + tag + "}}", escape(value, quote=True))
    html = html.replace("{{JSON}}", json.dumps(data).replace("<", r"\u003c"))
    (dest / "index.html").write_text(html)
    index = (ROOT / "llms.txt").read_text()
    paths = re.findall(r"\]\(([^)]+)\)", index)
    texts = []
    for path in paths:
        index = index.replace("](" + path + ")", "](" + RAW + path + ")")
        texts.append(f"Source {RAW}{path}\n\n" + (ROOT / path).read_text())
    (dest / "llms.txt").write_text(index)
    (dest / "llms-full.txt").write_text("\n\n---\n\n".join(texts))
    (dest / "sitemap.xml").write_text(
        '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"><url><loc>'
        + escape(base) + '</loc></url></urlset>\n')
    if url.path in ("", "/"):
        (dest / "robots.txt").write_text(f"User-agent: *\nAllow: /\nSitemap: {base}sitemap.xml\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base", help="Canonical URL of the future site")
    args = parser.parse_args()
    build(ROOT / "target/site", args.base)

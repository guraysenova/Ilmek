"""Offline checks for the README, agent index, GitHub metadata and static page."""
import json
from pathlib import Path
import re
import runpy
import tempfile
import unittest
from xml.etree import ElementTree

site = runpy.run_path(str(Path(__file__).with_name("build-site.py")))
ROOT = site["ROOT"]


class PublicDocs(unittest.TestCase):
    def test_links(self):
        guides = [ROOT / name for name in ("README.md", "CONTRIBUTING.md", "llms.txt", "AGENTS.md",
                                            ".github/copilot-instructions.md")]
        for page in guides + list((ROOT / "docs").glob("*.md")):
            text = page.read_text()
            for link in re.findall(r'\]\(([^)]+)\)|<(?:img src|a href)="([^"]+)"', text):
                dest = link[0] or link[1]
                if dest.startswith("#"):
                    headings = re.findall(r'^## (.+)$', text, re.M)
                    self.assertIn(dest[1:], [s.lower().replace(" ", "-") for s in headings])
                elif not dest.startswith("https://"):
                    self.assertTrue((page.parent / dest.split("#")[0]).exists(), (page, dest))

    def test_metadata(self):
        topics = json.loads((ROOT / ".github/repository.json").read_text())["topics"]
        self.assertTrue(0 < len(topics) <= 20)
        self.assertEqual(len(topics), len(set(topics)))
        for topic in topics:
            self.assertRegex(topic, r"^[a-z0-9-]{1,50}$")
        self.assertIn('license = "MIT"', (ROOT / "Cargo.toml").read_text())
        self.assertIn("MIT License", (ROOT / "LICENSE").read_text())

    def test_site(self):
        with tempfile.TemporaryDirectory() as temp:
            for subdir in ("", "Ilmek/"):
                dest = Path(temp) / ("sub" if subdir else "root")
                base = "https://example.org/" + subdir
                site["build"](dest, base)
                page = (dest / "index.html").read_text()
                self.assertNotIn("{{", page)
                data = json.loads(re.search(r'application/ld\+json">(.+?)</script>', page)[1])
                self.assertEqual(data["url"], base)
                self.assertEqual(data["name"], "Ilmek")
                self.assertEqual(ElementTree.parse(dest / "sitemap.xml").findtext(".//{*}loc"), base)
                self.assertEqual((dest / "robots.txt").exists(), not subdir)
                self.assertIn(site["RAW"] + "AGENTS.md", (dest / "llms.txt").read_text())
                self.assertIn("Pull all", (dest / "llms-full.txt").read_text())
                self.assertIn('stroke="currentColor"', page)
                self.assertIn('href="ilmek.svg"', page)
                for asset in ("ilmek.png", "ilmek.svg", "workspace.png"):
                    self.assertTrue((dest / asset).is_file())


if __name__ == "__main__":
    unittest.main()

"""Localized mobile listings for the additional OFF42 storefronts."""
import csv
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
# Google Play locale for each OFF42 site language. Apple codes come from the existing App Store locale table.
PLAY = {
    "ar": "ar", "de": "de-DE", "es": "es-ES", "fil": "fil", "fr": "fr-FR",
    "hu": "hu-HU", "id": "id", "it": "it-IT", "ja": "ja-JP", "ko": "ko-KR",
    "ms": "ms", "pl": "pl-PL", "pt": "pt-BR", "th": "th", "tr": "tr-TR",
    "vi": "vi", "zh-Hans": "zh-CN", "zh-Hant": "zh-TW",
}


def catalogs():
    colors = {app: fields["color"] for app, fields in json.loads((HERE / "en-US.json").read_text()).items()}
    result = {}
    for language, play in PLAY.items():
        apple = json.loads((HERE.parent / "mac/listings" / (language + ".json")).read_text())["appStoreLocale"]
        result[play] = {"siteLanguage": language, "appStoreLocale": apple, "apps": {}}
    with (HERE / "translations.tsv").open(encoding="utf-8", newline="") as entries:
        for row in csv.DictReader(entries, delimiter="\t"):
            language, app = row["language"], row["app"]
            fields = {
                "name": app + " – " + row["name"], "subtitle": row["subtitle"], "short": row["short"],
                "description": row["short"] + "\n\n" + row["details"], "keywords": row["keywords"],
                "headline": row["subtitle"], "color": colors[app],
            }
            apps = result[PLAY[language]]["apps"]
            if app in apps:
                raise ValueError(f"Duplicate mobile listing: {language}/{app}")
            for key, limit in (("name", 30), ("subtitle", 30), ("short", 80), ("description", 4000), ("keywords", 100)):
                text = fields[key]
                size = len(text.encode("utf-8")) if key == "keywords" else len(text)
                if not text.strip() or size > limit:
                    raise ValueError(f"{language}/{app}/{key}: {size} (limit {limit})")
            apps[app] = fields
    for play, catalog in result.items():
        if catalog["apps"].keys() != colors.keys():
            raise ValueError(f"{play}: expected {', '.join(colors)}")
    return result

"""Regenerates the built-in word lists in words/ from wordfreq (data: CC-BY-SA 4.0).

Run from the repo root (needs Nix, or `pip install wordfreq==3.0.2`):
    nix shell --impure --expr 'with import (builtins.getFlake "nixpkgs") {}; python3.withPackages (p: [p.wordfreq])' -c python3 scripts/wordlists.py

wordfreq lowercases every word. German nouns and names get their capital back from two more
sources, downloaded once into .wordlists-cache/ (see casing() below):
- Tatoeba's German sentences (CC-BY 2.0 FR): how often each spelling shows up mid-sentence
- german-nouns (CC-BY-SA 4.0, from Wiktionary): every form of every German noun
"""

import bz2
import csv
import os
import re
import urllib.request
from collections import Counter

from wordfreq import top_n_list, zipf_frequency

CACHE = ".wordlists-cache"
TATOEBA = "https://downloads.tatoeba.org/exports/per_language/deu/deu_sentences.tsv.bz2"
NOUNS = (
    "https://raw.githubusercontent.com/gambolputty/german-nouns/"
    "da71a2bc519b952b28c9b0b80971cff6efb508f6/german_nouns/nouns.csv"
)
# Capitalized as the polite form (`Sie`, `Ihnen`), lowercase otherwise: lowercase out of context.
KEEP_LOWER = {"de": set("sie ihnen ihr ihre ihrer ihren ihrem ihres".split())}

LANGS = {
    "english": "en",
    "french": "fr",
    "german": "de",
    "spanish": "es",
    "italian": "it",
    "portuguese": "pt",
}
SIZES = {"": 200, "_1k": 1000, "_10k": 10000}
# Single letters that are real words; others ("l", "d", "s") are elision/contraction leftovers.
LETTERS = {
    "en": {"a"},
    "fr": {"a", "à", "y"},
    "de": set(),
    "es": {"a", "e", "o", "u", "y"},
    "it": {"a", "e", "è", "i", "o"},
    "pt": {"a", "à", "e", "é", "o"},
}
# Profanity and slurs per language: a typing test shouldn't show them. Extend when you spot one.
# Per language because a slur in one is a plain word in another (`con`, `negro`, `fica`); the
# English set applies to every language since English words show up in every corpus.
BLOCKED = {
    code: set(words.split())
    for code, words in {
        "en": """
            fuck fucking fucked fucker fuckin motherfucker shit shitty bullshit bitch bitches dick dicks
            cock pussy cunt asshole ass bastard damn whore slut slutty nigga nigger niggas fag faggot
            retard retarded porn porno sex sexy horny tits boobs penis vagina dildo cum rape raped
        """,
        "fr": """
            merde putain pute putes salope salopes connard connards connasse con cons conne enculé
            enculer bite chier chiant nique niquer pd pédé tapette nègre bordel cul couille couilles
            foutre branleur pétasse bouffon débile porno sexe
        """,
        "de": """
            scheiße scheisse scheiß scheiss arsch arschloch fick ficken fickt gefickt hure huren
            schlampe fotze wichser schwanz schwuchtel neger nutte nutten missgeburt spast mongo titten
            porno sex ss
        """,
        "es": """
            mierda puta putas puto putos joder jodido jodida coño cabrón cabrona pendejo pendeja polla
            culo gilipollas hostia maricón marica follar verga chingar chingada chinga pinche zorra
            mamada negrata porno sexo
        """,
        "it": """
            cazzo cazzi merda stronzo stronza stronzi puttana troia vaffanculo fottere fottuto culo figa
            minchia coglione coglioni frocio negro negri cazzata porno sesso
        """,
        "pt": """
            caralho foda foder fodido fodase puta putas merda buceta cu cuzão viado arrombado
            vagabunda fdp pqp porra porno sexo
        """,
    }.items()
}


def words(code, n, spell):
    """The n most common words, each through `spell`, which drops a word by returning None."""
    out = []
    for w in top_n_list(code, n * 2):
        if w.isalpha() and w not in BLOCKED[code] | BLOCKED["en"] and (len(w) > 1 or w in LETTERS[code]):
            w = spell(w)
            if w is None or w in out:
                continue
            out.append(w)
            if len(out) == n:
                return out
    raise SystemExit(f"{code}: only {len(out)} words, wanted {n}")


def fetch(url):
    path = os.path.join(CACHE, url.rsplit("/", 1)[1])
    if not os.path.exists(path):
        os.makedirs(CACHE, exist_ok=True)
        print(f"downloading {url}")
        urllib.request.urlretrieve(url, path)
    return path


def german_casing():
    """Maps a lowercase wordfreq word to its usual German spelling, or None to drop it.

    Mid-sentence counts in Tatoeba decide (sentence starts are skipped, they capitalize
    anything): the most frequent spelling wins (`haus` / `Haus`, `usa` / `USA`, `GmbH`). A
    capitalized form only wins when it is a noun form in german-nouns, all caps, or never
    written lowercase (names): adjectives in
    fixed phrases (`im Allgemeinen`, `das Wichtigste`) stay lowercase. Words seen fewer than 5
    times fall back to german-nouns alone.

    English words (`the`, `you`, `game`) are dropped: in English's top 10k, a lot more frequent
    in English than in German by wordfreq, and rare in Tatoeba (which quotes English at times).

    wordfreq spells `ß` as `ss` (Swiss German): each `ss` spelling competes with its `ß` one.
    """
    nouns = set()
    csv.field_size_limit(1 << 30)
    with open(fetch(NOUNS), encoding="utf-8", newline="") as f:
        rows = csv.reader(f)
        next(rows)
        for row in rows:
            if "Substantiv" in row[1]:
                for cell in [row[0], *row[7:]]:
                    nouns.update(w.strip() for w in cell.split(","))
    counts = Counter()
    token = re.compile(r"\w+")
    with bz2.open(fetch(TATOEBA), "rt", encoding="utf-8") as f:
        for line in f:
            sentence = line.rstrip("\n").split("\t", 2)[2]
            for m in token.finditer(sentence):
                before = sentence[: m.start()].rstrip()
                if before and before[-1] not in '.!?:"„“«»‚‘(-–—':
                    counts[m.group()] += 1

    english = set(top_n_list("en", 10000))

    spellings = {}
    for form, n in counts.items():
        spellings.setdefault(form.lower(), Counter())[form] = n

    def seen(w):
        return sum(spellings.get(w, Counter()).values())

    def cased(w):
        title = w[:1].upper() + w[1:]
        if w in english and seen(w) < 50 and zipf_frequency(w, "en") - zipf_frequency(w, "de") >= 1.5:
            return None
        if seen(w) < 5:
            return title if title in nouns else w
        best = spellings[w].most_common(1)[0][0]
        if best[0].isupper() and counts[w] and best not in nouns and not best.isupper():
            return w
        return best

    def spell(w):
        if w in KEEP_LOWER["de"]:
            return w
        # Every `ss` turned into `ß` at once: words with both (`Schlussstrasse`) are rare enough.
        sharp = w.replace("ss", "ß")
        return cased(sharp if seen(sharp) > seen(w) else w)

    return spell


CASING = {"de": german_casing}

for name, code in LANGS.items():
    spell = CASING[code]() if code in CASING else (lambda w: w)
    for suffix, n in SIZES.items():
        with open(f"words/{name}{suffix}.txt", "w", encoding="utf-8") as f:
            f.write("\n".join(words(code, n, spell)) + "\n")

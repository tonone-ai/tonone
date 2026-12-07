import importlib.util
from pathlib import Path

_p = Path(__file__).resolve().parents[1] / "scripts" / "form-deal" / "deal.py"
_s = importlib.util.spec_from_file_location("deal", _p)
deal = importlib.util.module_from_spec(_s)
_s.loader.exec_module(deal)


def test_clay_accent_flagged():
    probs = deal.basin_problems({"bg": "#FFFFFF", "accent": "#D97757"})
    assert any("terracotta" in p for p in probs)


def test_other_accents_not_flagged():
    for acc in ("#2563EB", "#B45309", "#0F766E"):
        assert deal.basin_problems({"bg": "#FFFFFF", "accent": acc}) == []

"""BiDi formatting of mixed Arabic/English documentation (CLAUDE.md, BiDi rule)."""
from t3ap import bidi

LRI, RLI, PDI, LRM = "⁦", "⁧", "⁩", "‎"


def fmt(text):
    return bidi.format_markdown(text)


def test_arabic_word_in_english_is_isolated():
    # «اكتب عربي» = U+0627 U+0643 U+062A U+0628 U+0020 U+0639 U+0631 U+0628 U+064A
    assert fmt("Arabic name «اكتب عربي» here.") == f"Arabic name «{RLI}اكتب عربي{PDI}» here."


def test_latin_in_arabic_paragraph_and_rtl_block():
    out = fmt("اضغط Win+Space لتختار Type3arabi 1.1.5 الآن.")
    assert out == (
        '<div dir="rtl">\n\n'
        f"اضغط {LRI}Win+Space{PDI} لتختار {LRI}Type3arabi 1.1.5{PDI} الآن.\n\n</div>"
    )


def test_idempotent():
    for text in [
        "Arabic name «اكتب عربي» here.",
        "اضغط Win+Space لتختار Type3arabi 1.1.5 الآن.",
        "- Common words (for example طيب, مصاري); Iraqi `ch` can be ج.",
        '| key | «مسح الكل» |\n|---|---|\n| x | y |',
        "### اكتب بالعربيزي، واقرأها بالعربية.",
    ]:
        once = fmt(text)
        assert fmt(once) == once


def test_never_inside_code_urls_or_identifiers():
    text = "See `اللّه // U+0627` and https://example.com/عربي then U+0627. Also t3a_tip.dll."
    out = fmt(text)
    assert "`اللّه // U+0627`" in out
    assert "https://example.com/عربي" in out
    # an Arabic paragraph around identifiers keeps them whole
    out = fmt("الملف t3a_tip.dll والرمز U+0627 والإصدار v1.1.5 هنا")
    for token in ("t3a_tip.dll", "U+0627", "v1.1.5"):
        assert f"{LRI}{token}{PDI}" in out


def test_fenced_code_is_untouched():
    text = "```\nاكتب Win+Space\n```"
    assert fmt(text) == text


def test_list_separators_split_arabic_items():
    out = fmt("for example طيب, مصاري and ص/ق")
    assert f"{RLI}طيب{PDI}, {RLI}مصاري{PDI}" in out
    assert f"{RLI}ص{PDI}/{RLI}ق{PDI}" in out


def test_author_lrm_kept_and_splits():
    out = fmt(f"punctuation ،{LRM} ؛{LRM} ؟{LRM} automatically")
    assert out.count(LRM) == 3
    assert f"{RLI}؛{PDI}{LRM}" in out


def test_arabic_quote_with_a_key_is_one_rtl_unit():
    out = fmt("Arabic UI: «نقرة: اللوحة اللاتينية · Ctrl+Space: حروف لاتينية».")
    assert out == f"Arabic UI: «{RLI}نقرة: اللوحة اللاتينية · {LRI}Ctrl+Space{PDI}: حروف لاتينية{PDI}»."


def test_rtl_list_item_heading_and_cell_are_wrapped_inline():
    assert fmt("- بند عربي طويل") == f"- {RLI}بند عربي طويل{PDI}"
    assert fmt("## عنوان") == f"## {RLI}عنوان{PDI}"
    table = "| a | b |\n|---|---|\n| x | هذه جملة عربية طويلة جداً هنا |"
    assert f"| {RLI}هذه جملة عربية طويلة جداً هنا{PDI} |" in fmt(table)


def test_short_bilingual_cell_stays_ltr():
    table = "| a | b |\n|---|---|\n| **Typing** · الكتابة | x |"
    assert f"| **Typing** · {RLI}الكتابة{PDI} |" in fmt(table)


def test_html_uses_bdi_and_isolates_in_options():
    html = (
        '<html lang="ar" dir="rtl"><p>قد يعيد Windows اللوحة</p>'
        '<option value="a">تلقائي / Auto</option><small>Show the ع icon</small></html>'
    )
    out = bidi.format_html(html)
    assert "قد يعيد <bdi>Windows</bdi> اللوحة" in out
    assert f"تلقائي / {LRI}Auto{PDI}</option>" in out
    assert "<small>Show the <bdi>ع</bdi> icon</small>" in out
    assert bidi.format_html(out) == out


def test_repository_docs_are_formatted():
    # Run `cd tools/pipeline && uv run t3ap bidi` after writing mixed Arabic/English docs or release notes.
    assert bidi.run(check=True) == 0

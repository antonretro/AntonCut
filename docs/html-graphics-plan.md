# HTML graphics and AI-built videos (plan, Nov 22)

Anthony wants AntonCut to build explainer-style videos the way newer AI
video tools do: give it a script and a voiceover, and it lays out the
timeline with gameplay, article cards, charts and captions. Graphics are
HTML + CSS (what AI writes best), rendered by AntonCut into clips.

## The look he showed (screenshots 2026-11-22 03:12-03:21 in Pictures\Screenshots)
A video-essay "paper" style:
- Warm beige paper background with a faint texture.
- Headlines in a tall, condensed, heavy font (like Anton / Bebas Neue), black.
- A yellow highlighter swipe behind a key word or number.
- A hand-drawn red circle round the important thing, with a small red serif
  note under it ("(remember this one)").
- **Price compare**: "STANDARD $79.99" vs "ULTIMATE $99.99".
- **Bar chart**: "NOT JUST GAMES." GTA V $6B+ (yellow bar) vs Avatar $2.9B and
  Endgame $2.8B (grey), a small source line, then "MOVIES INCLUDED." with the
  highlighter. Bars grow in.
- **Article card**: a news headline set big, one word highlighted in yellow,
  the site's breadcrumb on top in red, a black source tag ("PC GAMER") bottom left.
- **Framed clip**: footage in a white photo frame, slightly tilted, on the
  paper, with a black caption label ("XQC'S FIRST 45 MINUTES OF GTA VI:
  RENOVATING") and a small credit tag.

## How it works in AntonCut
1. **HTML graphic** element: HTML + CSS (with CSS animations), rendered frame
   by frame by Microsoft Edge in the background (already on the PC, no
   download) with time stepped exactly, so animations stay in sync. Becomes
   a see-through clip on the timeline; re-rendered when changed.
2. **Templates with fields**: a graphic can mark text as fields
   (`{{price_left}}`, `{{headline}}`, `{{highlight}}`). Saved as a title
   preset, it shows in the Titles tab like the built-in ones; the fields are
   edited in the Inspector, no HTML needed.
3. **Save anything as a preset**: any graphic the AI made, or any title, can be
   saved as the user's own preset.
4. **AI tools**: `create_html_graphic` (HTML/CSS, fields, length), `edit_html_graphic`,
   `save_as_title_preset`; and `build_from_script` (script + voiceover: words
   timed, footage found by footage search, graphics placed on the right words).
5. **Starter kit "Paper explainer"**: the four layouts above, plus headline,
   quote, number counter, list, timeline, and source tag, all in that style.

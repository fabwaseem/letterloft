# Letterloft design

**Who it is for.** Someone with a drive full of old mail: a small firm, an archivist, a lawyer. They want to find one letter among a million, trust what they see and hand it on.

**The idea.** An attic of tied letters. Each year of mail is a stack on a shelf, tied with twine. Untie a year and it opens into its months. The stacks are not decoration: their height is the number of letters, the bright sheets are the ones that match the search, and pulling one filters the list.

## Where the boldness goes

One place: the shelf. Everything around it is a quiet, exact tool. Three small echoes keep it in one world: the airmail edge on a letter, the round postmark with the date, and twine for progress.

## Colour

| Name | Light | Dark | Use |
|---|---|---|---|
| ground | `#D9E2E8` airmail tissue | `#1B1715` attic dusk | window, shelf wall |
| panel | `#E8EEF2` | `#241F1B` | side list, toolbars |
| sheet | `#FCFBF7` letter paper | `#2D2722` | letters, list, dialogs |
| ink | `#1B2838` blue-black ink | `#EFE6DA` | text |
| blue | `#1F4E9E` | `#9DBDF2` | selection, links, main actions |
| red | `#B92D27` | `#F2938A` | danger, second airmail colour |
| twine | `#96682F` | `#D0A265` | progress, the tie, stars |

Light and dark are tuned apart. Dark is warm timber, never blue-black. Mail that brings its own HTML colours is always shown on light paper, because its author chose colours for white.

Blue means "chosen" and nothing else. Red means danger, except inside the airmail stripe.

## Type

- **Cabin** for the tool: 13 px, 600 for emphasis. Its humanist shapes are friendly at small sizes.
- **Lora** for what people wrote: subjects, message text, the years on the shelf. If it is in Lora, somebody's letter said it.
- Checksums and raw source use the system's fixed-width font. Numbers in columns are tabular.
- Sizes: 11, 12, 13, 15, 18, 24. Letters themselves are 16 px and can be set from 13 to 24.
- Sentence case everywhere. No capitals for labels.

## Layout

```
┌ title bar: views │ search ────────────────────────────── _ □ × ┐
│ shelf   ▤ ▤ ▥ ▤ [▤ J F M A M J J A S O N D] ▥ ▤ ▤               │
├────────────┬──────────────────┬─────────────────────────────────┤
│ archives   │ letters found    │  ////////// airmail edge /////  │
│ folders    │ (virtual list)   │  Subject               (postmark)│
│ searches   │                  │  message, at most 74 characters │
├────────────┴──────────────────┴─────────────────────────────────┤
│ status: what is being read, exports, messages with undo          │
└──────────────────────────────────────────────────────────────────┘
```

Left aligned throughout. Panels touch; there are no floating cards. Corners are 3 px on controls and 0 on paper. Only things that float (menus, dialogs) cast a shadow.

At 1024 px the side list folds into a menu button. The shelf can be folded to a single line.

## Letters that are not there

The Missing view shows an absence, so it must never look like the real thing.

- A missing letter has a dashed red outline, a dashed envelope and the line "Read from a quote. This is not the letter itself." Real letters have the airmail edge.
- The strip of months sets missing letters on top of the ones that exist. Months with far fewer letters than usual are hatched, not coloured in, since they are only a hint.
- In a changed quote, the letter's own words are underlined in blue and the quote's in dashed red, so the difference survives without colour.
- "Found again" lists real letters, so it uses the plain list.
- The red number beside "Missing" is the only count in the title bar.

## Paper

Printed letters and the evidence package keep the airmail edge, Georgia for what people wrote and Segoe UI for the rest, or what the system has in their place. Page numbers stand at the lower right, the name of the case at the lower left.

## Behaviour

- Notices live in the status line. They never cover a letter or take the focus.
- Motion answers an action: a year opens in 200 ms, a dialog in 140 ms. Nothing moves by itself, and reduced motion turns it off.
- Every long task has a real count and a Stop button.
- Taking something away offers Undo; what cannot be undone asks first and names what is lost.
- Focus is a 2 px blue ring with a gap. Everything works from the keyboard; `?` shows how.

## Words

Messages are "letters". Files on disk are "archives". Unsafe files are "risky", with the reason in one sentence. Evidence mode "records"; it never "certifies".

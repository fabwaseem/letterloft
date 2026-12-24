// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
// Writes the sample archive that comes with the app: twelve years of mail of an invented bakery.
// Usage: node tools/sample.mjs, which leaves EML files in .fixtures/sample. Then
//   cargo run --example pack -- ../.fixtures/sample ../.fixtures/sample.pst sample/sample.zip
// Every person, firm and address here is invented. All addresses end in .example, which is
// reserved and leads nowhere.
import { createHash } from "node:crypto";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { crc32 } from "node:zlib";
import { chromium } from "@playwright/test";

const out = resolve(import.meta.dirname, "../.fixtures/sample");
rmSync(out, { recursive: true, force: true });
rmSync(`${out}-lost`, { recursive: true, force: true });

let seed = 20030414;
const rnd = () => {
  seed = (seed * 1664525 + 1013904223) >>> 0;
  return seed / 2 ** 32;
};
const pick = (a) => a[Math.floor(rnd() * a.length)];
const int = (a, b) => a + Math.floor(rnd() * (b - a + 1));

const P = {
  nora: ["Nora Whitfield", "nora@harbourstreetbakery.example"],
  tomas: ["Tomas Reyl", "tomas@harbourstreetbakery.example"],
  ines: ["Ines Cardoso", "ines@cardosobooks.example"],
  peter: ["Peter Aldous", "orders@millbrookflour.example"],
  grace: ["Grace Okoro", "grace@islandferrycafe.example"],
  samir: ["Samir Haddad", "samir@haddadbuilders.example"],
  lena: ["Lena Voss", "lena@vossdrawings.example"],
  council: ["Port Ellery Council", "licensing@portellery.example"],
  hal: ["Hal Whitfield", "hal.whitfield@postbox.example"],
  market: ["Quay Market", "news@quaymarket.example"],
  ovens: ["Dahl Ovens", "service@dahlovens.example"],
};

/* Files ------------------------------------------------------------------- */

function zip(files) {
  const parts = [];
  const dir = [];
  let at = 0;
  for (const [name, text] of files) {
    const data = Buffer.from(text);
    const n = Buffer.from(name);
    const head = Buffer.alloc(30);
    head.writeUInt32LE(0x04034b50, 0);
    head.writeUInt16LE(20, 4);
    head.writeUInt16LE(0x21, 12);
    head.writeUInt32LE(crc32(data), 14);
    head.writeUInt32LE(data.length, 18);
    head.writeUInt32LE(data.length, 22);
    head.writeUInt16LE(n.length, 26);
    const c = Buffer.alloc(46);
    c.writeUInt32LE(0x02014b50, 0);
    c.writeUInt16LE(20, 4);
    head.copy(c, 6, 4, 30);
    c.writeUInt32LE(at, 42);
    parts.push(head, n, data);
    dir.push(c, n);
    at += 30 + n.length + data.length;
  }
  const d = Buffer.concat(dir);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(files.length, 8);
  end.writeUInt16LE(files.length, 10);
  end.writeUInt32LE(d.length, 12);
  end.writeUInt32LE(at, 16);
  return Buffer.concat([...parts, d, end]);
}
const xml = (s) => String(s).replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
const HEAD = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>';
const rels = (type, target) =>
  `${HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/${type}" Target="${target}"/></Relationships>`;
const types = (part, type, more = "") =>
  `${HEAD}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="${part}" ContentType="application/vnd.openxmlformats-officedocument.${type}+xml"/>${more}</Types>`;
const docx = (lines) =>
  zip([
    ["[Content_Types].xml", types("/word/document.xml", "wordprocessingml.document.main")],
    ["_rels/.rels", rels("officeDocument", "word/document.xml")],
    [
      "word/document.xml",
      `${HEAD}<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>${lines
        .map((l) => `<w:p><w:r><w:t xml:space="preserve">${xml(l)}</w:t></w:r></w:p>`)
        .join("")}</w:body></w:document>`,
    ],
  ]);
const xlsx = (rows) =>
  zip([
    [
      "[Content_Types].xml",
      types(
        "/xl/workbook.xml",
        "spreadsheetml.sheet.main",
        '<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>',
      ),
    ],
    ["_rels/.rels", rels("officeDocument", "xl/workbook.xml")],
    ["xl/_rels/workbook.xml.rels", rels("worksheet", "worksheets/sheet1.xml")],
    [
      "xl/workbook.xml",
      `${HEAD}<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>`,
    ],
    [
      "xl/worksheets/sheet1.xml",
      `${HEAD}<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>${rows
        .map(
          (r, y) =>
            `<row r="${y + 1}">${r
              .map((v, x) => {
                const ref = `${String.fromCharCode(65 + x)}${y + 1}`;
                return typeof v === "number"
                  ? `<c r="${ref}"><v>${v}</v></c>`
                  : `<c r="${ref}" t="inlineStr"><is><t>${xml(v)}</t></is></c>`;
              })
              .join("")}</row>`,
        )
        .join("")}</sheetData></worksheet>`,
    ],
  ]);

const browser = await chromium.launch({ channel: "msedge" });
const page = await browser.newPage();
async function picture(svg, w, h, type = "jpeg") {
  await page.setViewportSize({ width: w, height: h });
  await page.setContent(`<body style="margin:0">${svg}</body>`);
  return page.screenshot(type === "png" ? { type } : { type, quality: 78 });
}
async function pdf(html) {
  await page.setContent(
    `<style>body{font:12px/1.5 Georgia;margin:48px}table{width:100%;border-collapse:collapse}td,th{padding:5px 0;border-bottom:1px solid #bbb;text-align:left}h1{font-size:22px}</style>${html}`,
  );
  return page.pdf({ format: "A4" });
}

/* Pictures: Lena's drawings ------------------------------------------------ */

const svg = (w, h, bg, body) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}"><rect width="${w}" height="${h}" fill="${bg}"/>${body}</svg>`;
function loaf(x, y, s, crust, cuts) {
  const slashes = Array.from({ length: cuts }, (_, i) => {
    const a = x - 90 * s + ((i + 0.7) * 180 * s) / cuts;
    return `<path d="M${a} ${y + 14 * s}q${14 * s} ${-44 * s} ${30 * s} ${-52 * s}" stroke="#f3dfba" stroke-width="${8 * s}" fill="none" stroke-linecap="round"/>`;
  }).join("");
  return `<ellipse cx="${x}" cy="${y + 44 * s}" rx="${128 * s}" ry="${12 * s}" fill="#0002"/><path d="M${x - 122 * s} ${y + 34 * s}c${-10 * s} ${-70 * s} ${60 * s} ${-92 * s} ${122 * s} ${-92 * s}s${132 * s} ${22 * s} ${122 * s} ${92 * s}c${-40 * s} ${14 * s} ${-204 * s} ${14 * s} ${-244 * s} 0Z" fill="${crust}"/><path d="M${x - 104 * s} ${y + 6 * s}c${10 * s} ${-40 * s} ${60 * s} ${-52 * s} ${104 * s} ${-52 * s}" stroke="#fff5" stroke-width="${6 * s}" fill="none" stroke-linecap="round"/>${slashes}`;
}
const front = (sign, wall, awning) => {
  const stripes = Array.from(
    { length: 12 },
    (_, i) =>
      `<path d="M${120 + i * 50} 236h50l-6 64a19 19 0 0 1-38 0z" fill="${i % 2 ? "#fbf6ea" : awning}"/>`,
  ).join("");
  return svg(
    840,
    600,
    "#cfe0e8",
    `<rect x="90" y="70" width="660" height="480" fill="${wall}"/><rect x="0" y="550" width="840" height="50" fill="#9aa5ab"/><rect x="120" y="170" width="600" height="62" fill="#22384d"/><text x="420" y="212" font-family="Georgia" font-size="34" fill="#f7ecd2" text-anchor="middle">${sign}</text>${stripes}<rect x="140" y="320" width="330" height="190" fill="#f6e7c5"/><rect x="540" y="310" width="140" height="240" fill="#22384d"/><rect x="560" y="330" width="100" height="120" fill="#f6e7c5"/>${loaf(220, 460, 0.42, "#b9762f", 3)}${loaf(330, 460, 0.42, "#8f5524", 4)}${loaf(420, 460, 0.3, "#c98a3c", 2)}<rect x="180" y="96" width="90" height="60" fill="#dfeef4"/><rect x="375" y="96" width="90" height="60" fill="#dfeef4"/><rect x="570" y="96" width="90" height="60" fill="#dfeef4"/>`,
  );
};
const label = (name, sub, colour) =>
  svg(
    640,
    640,
    "#efe7d8",
    `<circle cx="320" cy="320" r="270" fill="${colour}"/><circle cx="320" cy="320" r="250" fill="none" stroke="#fdf6e6" stroke-width="4"/><text x="320" y="240" font-family="Georgia" font-size="54" fill="#fdf6e6" text-anchor="middle">${name}</text><text x="320" y="286" font-family="Georgia" font-size="24" fill="#fdf6e6" text-anchor="middle">${sub}</text>${loaf(320, 400, 1.1, "#d79a4b", 4)}`,
  );
const plan = (rooms) =>
  svg(
    900,
    620,
    "#f7f7f2",
    `<rect x="60" y="60" width="780" height="500" fill="none" stroke="#223" stroke-width="7"/>${rooms
      .map(
        ([x, y, w, h, t, a]) =>
          `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#e6eef2" stroke="#223" stroke-width="3"/><text x="${x + w / 2}" y="${y + h / 2}" font-family="Segoe UI" font-size="20" text-anchor="middle" fill="#223">${t}</text><text x="${x + w / 2}" y="${y + h / 2 + 24}" font-family="Segoe UI" font-size="15" text-anchor="middle" fill="#567">${a}</text>`,
      )
      .join("")}`,
  );
const still = (crusts, bg) =>
  svg(
    900,
    600,
    bg,
    `<rect y="410" width="900" height="190" fill="#b58a5c"/>${crusts.map(([x, y, s, c, n]) => loaf(x, y, s, c, n)).join("")}`,
  );
const poster = (year, colour) =>
  svg(
    620,
    860,
    colour,
    `<text x="310" y="130" font-family="Georgia" font-size="58" fill="#fdf6e6" text-anchor="middle">Quay Market</text><text x="310" y="180" font-family="Georgia" font-size="28" fill="#fdf6e6" text-anchor="middle">first Saturday in June ${year}</text><path d="M0 640q78-46 155 0t155 0t155 0t155 0v220H0z" fill="#1f4e9e"/><path d="M180 600h260l-40 70H220z" fill="#c8352e"/><path d="M300 600V380l120 190z" fill="#fdf6e6"/><path d="M290 600V420l-80 150z" fill="#fdf6e6"/>${loaf(310, 300, 0.7, "#d79a4b", 3)}`,
  );

const art = {
  front1: await picture(front("Harbour Street Bakery", "#d9c3a0", "#c8352e"), 840, 600),
  front2: await picture(front("Harbour Street Bakery", "#e8e0d0", "#1f4e9e"), 840, 600),
  front3: await picture(front("The Station Oven", "#b7c4b1", "#a3522a"), 840, 600),
  rye: await picture(label("Dark Rye", "baked before the ferry", "#4c3325"), 640, 640),
  sour: await picture(label("Harbour Sour", "two days old, by design", "#27506b"), 640, 640),
  stollen: await picture(label("Stollen", "Christmas, once a year", "#8c2f2b"), 640, 640),
  plan1: await picture(
    plan([
      [64, 64, 300, 220, "Shop", "31 m²"],
      [364, 64, 472, 220, "Bakery", "52 m²"],
      [64, 284, 300, 272, "Store", "38 m²"],
      [364, 284, 300, 272, "Oven", "33 m²"],
      [664, 284, 172, 272, "Yard", "19 m²"],
    ]),
    900,
    620,
    "png",
  ),
  plan2: await picture(
    plan([
      [64, 64, 420, 300, "Shop and tables", "58 m²"],
      [484, 64, 352, 300, "Kitchen", "49 m²"],
      [64, 364, 260, 192, "Platform side", "23 m²"],
      [324, 364, 512, 192, "Oven and cooling", "45 m²"],
    ]),
    900,
    620,
    "png",
  ),
  loaves1: await picture(
    still(
      [
        [240, 380, 1, "#b9762f", 4],
        [560, 400, 1.2, "#6f4220", 5],
        [780, 430, 0.7, "#cf9446", 2],
      ],
      "#dfe6e2",
    ),
    900,
    600,
  ),
  loaves2: await picture(
    still(
      [
        [200, 420, 0.8, "#5a3519", 3],
        [450, 380, 1.3, "#a9672a", 6],
        [730, 410, 0.9, "#d29a4c", 3],
      ],
      "#e9d9c9",
    ),
    900,
    600,
  ),
  loaves3: await picture(
    still(
      [
        [300, 390, 1.2, "#8a4f22", 3],
        [660, 390, 1.2, "#8a4f22", 3],
      ],
      "#cbd8e2",
    ),
    900,
    600,
  ),
  logo: await picture(
    svg(
      260,
      64,
      "#ffffff",
      `<text x="0" y="30" font-family="Georgia" font-size="22" fill="#22384d">Harbour Street Bakery</text><text x="0" y="52" font-family="Georgia" font-size="14" fill="#8a4f22">open from six, closed when empty</text>`,
    ),
    260,
    64,
    "png",
  ),
};
for (const y of [2005, 2007, 2009, 2011, 2013])
  art[`market${y}`] = await picture(poster(y, pick(["#2e6f73", "#8c4a2f", "#5b6f35", "#754668"])), 620, 860);

const money = (n) => n.toFixed(2);
async function invoice(no, date, lines) {
  const sum = lines.reduce((a, [, n, p]) => a + n * p, 0);
  return pdf(
    `<h1>Millbrook Flour Mill</h1><p>Invoice ${no}<br>Date ${date}<br>To Harbour Street Bakery, 14 Harbour Street, Port Ellery</p><table><tr><th>Item<th>Sacks<th>Price<th>Sum</tr>${lines
      .map(([t, n, p]) => `<tr><td>${t}<td>${n}<td>${money(p)}<td>${money(n * p)}</tr>`)
      .join(
        "",
      )}<tr><th>Total<th><th><th>${money(sum)}</tr></table><p>Payable within 30 days. Thank you for your trade.</p>`,
  );
}

/* Mail ---------------------------------------------------------------------- */

const letters = [];
let number = 0;
const word = (s) => (/^[\x20-\x7e]*$/.test(s) ? s : `=?UTF-8?B?${Buffer.from(s).toString("base64")}?=`);
const who = ([n, a]) => `${/^[\w ]+$/.test(n) ? n : word(n)} <${a}>`;
const b64 = (d) => Buffer.from(d).toString("base64").replace(/.{76}/g, "$&\r\n");

/** Adds a letter and gives back what an answer needs. */
function mail({
  folder,
  from,
  to,
  cc,
  at,
  subject,
  text,
  html,
  files = [],
  inline = [],
  re,
  unread,
  flag,
  lost,
}) {
  const date = new Date(at);
  const id = `<${date.getUTCFullYear()}${String(++number).padStart(5, "0")}@${from[1].split("@")[1]}>`;
  // Port Ellery keeps summer time from April to October.
  const zone = date.getUTCMonth() > 2 && date.getUTCMonth() < 9 ? 60 : 0;
  const local = new Date(at + zone * 60_000).toUTCString().replace("GMT", zone ? "+0100" : "+0000");
  const head = [
    `Message-ID: ${id}`,
    `Date: ${local}`,
    `From: ${who(from)}`,
    `To: ${to.map(who).join(", ")}`,
    cc && `Cc: ${cc.map(who).join(", ")}`,
    `Subject: ${word(subject)}`,
    re && `In-Reply-To: ${re.id}`,
    re && `References: ${[...re.chain, re.id].join(" ")}`,
    flag && "Importance: high",
    unread ? undefined : "X-Read: yes",
    "MIME-Version: 1.0",
  ].filter(Boolean);
  const part = (h, d) => `${h.join("\r\n")}\r\nContent-Transfer-Encoding: base64\r\n\r\n${b64(d)}\r\n`;
  const mark = (n) =>
    `=_${createHash("sha1")
      .update(id + n)
      .digest("hex")
      .slice(0, 20)}`;
  const wrap = (kind, parts, n) => {
    const m = mark(n);
    return `Content-Type: multipart/${kind}; boundary="${m}"\r\n\r\n${parts.map((p) => `--${m}\r\n${p}`).join("")}--${m}--\r\n`;
  };
  let body = part(['Content-Type: text/plain; charset="utf-8"'], text);
  if (html) {
    let h = part(['Content-Type: text/html; charset="utf-8"'], html);
    if (inline.length)
      h = wrap(
        "related",
        [
          h,
          ...inline.map(([name, type, d]) =>
            part(
              [
                `Content-Type: ${type}; name="${name}"`,
                `Content-ID: <${name}>`,
                `Content-Disposition: inline; filename="${name}"`,
              ],
              d,
            ),
          ),
        ],
        "r",
      );
    body = wrap("alternative", [body, h], "a");
  }
  if (files.length)
    body = wrap(
      "mixed",
      [
        body,
        ...files.map(([name, type, d]) =>
          part(
            [`Content-Type: ${type}; name="${name}"`, `Content-Disposition: attachment; filename="${name}"`],
            d,
          ),
        ),
      ],
      "m",
    );
  const m = {
    folder,
    lost,
    at,
    id,
    subject,
    from,
    to,
    text,
    chain: re ? [...re.chain, re.id] : [],
    raw: `${head.join("\r\n")}\r\n${body}`,
  };
  letters.push(m);
  return m;
}
const first = (p) => p[0].split(" ")[0];
/** The mill's old program writes 3/5/2009, the others the day and the time on their own clock. */
const stampOf = (d, from) => {
  if (from === P.peter) return `${d.getUTCDate()}/${d.getUTCMonth() + 1}/${d.getUTCFullYear()}`;
  const l = new Date(d.getTime() + (d.getUTCMonth() > 2 && d.getUTCMonth() < 9 ? 3_600_000 : 0));
  const two = (n) => String(n).padStart(2, "0");
  return `${l.getUTCDate()} ${NAMES[l.getUTCMonth()]} ${l.getUTCFullYear()} at ${two(l.getUTCHours())}:${two(l.getUTCMinutes())}`;
};
/** An answer, some hours later, with the letter it answers below. */
function answer(m, from, text, o = {}) {
  const hours = o.hours ?? int(1, 20);
  let at = m.at + hours * 3_600_000 + int(0, 59) * 60_000;
  const h = new Date(at).getUTCHours();
  if (h < 5 || h > 21) at += 9 * 3_600_000;
  const d = new Date(m.at);
  const quote = (o.quoted ?? m.text)
    .split("\n")
    .filter((l) => !l.startsWith(">"))
    .slice(0, 9)
    .map((l) => `> ${l}`.trimEnd())
    .join("\n");
  const to = o.to ?? [m.from[1] === from[1] ? m.to[0] : m.from];
  return mail({
    folder: o.folder ?? (from === P.nora ? "Sent" : m.folder === "Sent" ? "Inbox" : m.folder),
    from,
    to,
    at,
    subject: m.subject.startsWith("Re: ") ? m.subject : `Re: ${m.subject}`,
    text: `${text}\n\nOn ${stampOf(d, from)}, ${m.from[0]} wrote:\n${quote}\n`,
    re: m,
    ...o.more,
  });
}
const day = (y, m, d, h = int(6, 17), min = int(0, 59)) => Date.UTC(y, m - 1, d, h, min);
const NAMES = "January February March April May June July August September October November December".split(
  " ",
);
const XLSX = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
const DOCX = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

/* The years ------------------------------------------------------------------ */

const flour = ["strong white", "wholemeal", "dark rye", "light rye", "spelt", "malted brown"];
const notes = [
  "The last rye was finer than usual. Nobody complained, but the dough drank more water.",
  "Please send the delivery before six, the lane is closed to vans after that.",
  "Could the driver leave the sacks inside the yard door? It rained on them last time.",
  "Tomas says the wholemeal from the new harvest is the best yet.",
  "We are short of paper sacks as well, 200 if you have them.",
  "No spelt this time, we still have two sacks from the holiday.",
  "The café order has grown, so this is more than usual.",
  "If the price has changed again please tell me before you load the van.",
];
const mill = [
  "All in stock. The van leaves here at four, so expect it a little before six.",
  "We can send everything but the spelt, which comes in on Thursday. I will put it on the next van.",
  "Booked. I have asked the driver to use the yard door.",
  "Done. The rye is from the Fenwick farm this month and a touch darker.",
  "That is all fine. The mill is shut on Monday for the stones to be dressed, so I will send it on Saturday.",
  "Booked. Wheat went up at the start of the month, the new list is below.",
];
const cafe = [
  ["the Saturday sailing is full, two coaches", "40 rolls, 12 harbour sour, 6 dark rye"],
  ["there is a school trip on the early boat", "90 rolls, 8 harbour sour, 4 trays of buns"],
  ["the wind has kept half the boats in", "20 rolls, 6 harbour sour"],
  ["the summer timetable starts and we open at seven", "60 rolls, 14 harbour sour, 8 dark rye"],
  ["we are down to one cook this week", "30 rolls, ready sliced if you can, 10 harbour sour"],
  ["the walking club is back", "50 rolls, 10 harbour sour, 20 cheese scones"],
];
const rota = [
  "Marta has the early shift on Tuesday and I take Wednesday.",
  "Joel asked for Friday off, his sister is getting married. I can cover.",
  "We need one more pair of hands on Saturday or the buns will not be ready.",
  "The new boy is quick but he salts everything twice. I will stand next to him this week.",
  "Marta is back on Monday. I put her on the ovens, not on lifting.",
];
const bake = [
  "Tried the rye with 78% water and a longer second rise. It opens better, but it sticks to the baskets.",
  "The starter was sluggish after the cold night. I fed it twice and moved it next to the oven.",
  "New shaping for the harbour sour: one fold less, colder dough. The crumb is wilder, and I like it.",
  "The seeds fall off the crust again. A wet cloth before rolling works better than egg.",
  "The buns want ten grams less sugar. Grace's customers say so too.",
  "I baked the test loaf ten minutes longer. The crust sings when it comes out.",
];
const books = [
  "The quarter is closed. Bread is up, cakes are flat and the electricity is the thing to watch.",
  "I need the till rolls for the last two weeks and the receipt for the new mixer.",
  "The bank has the payment from the café twice. I will ask them to send one back.",
  "Wages are ready. Please sign the sheet and send it back by Thursday.",
  "Two invoices from the mill have the same number. Did you pay both?",
];
const family = [
  "Mum found the photograph of the shop from 1961. The sign was green then!",
  "We are coming down for the weekend. Keep us a loaf of the dark one, and one for the train.",
  "Your nephew told his class that his aunt invented bread. I did not correct him.",
  "Did you sleep at all this week? Ring me on Sunday, not before ten.",
  "I put the old order books in a box for you. Grandad wrote a rye recipe on the back of one.",
];

const weight = {
  2003: 0.3,
  2004: 0.5,
  2005: 0.65,
  2006: 0.9,
  2007: 0.75,
  2008: 1.05,
  2009: 0.9,
  2010: 1.35,
  2011: 1.1,
  2012: 1.3,
  2013: 0.85,
  2014: 0.45,
};
let bill = 1180;
for (let y = 2003; y <= 2014; y++) {
  const w = weight[y];
  for (let m = y === 2003 ? 4 : 1; m <= (y === 2014 ? 9 : 12); m++) {
    const month = `${NAMES[m - 1]} ${y}`;
    // Flour: an order, an answer, and the invoice at the end of the month.
    for (let k = 0; k < (w > 1 ? 2 : 1); k++) {
      if (rnd() > 0.55 + w * 0.4) continue;
      const kinds = [...flour].sort(() => rnd() - 0.5).slice(0, int(2, 4));
      const order = mail({
        folder: "Sent",
        from: P.nora,
        to: [P.peter],
        at: day(y, m, int(2, 11) + k * 12),
        subject: `Flour for ${k ? "the second half of" : "the start of"} ${month}`,
        text: `Hello Peter,\n\nplease send us\n\n${kinds.map((f) => `  ${int(2, 9)} sacks of ${f}`).join("\n")}\n\n${pick(notes)}\n\nNora`,
      });
      const a = answer(
        order,
        P.peter,
        `Good morning Nora,\n\n${pick(mill)}\n\nPeter Aldous\nMillbrook Flour Mill`,
        { folder: "Inbox/Suppliers" },
      );
      if (rnd() < 0.25)
        answer(
          a,
          P.nora,
          pick([
            "Thank you, that suits us.",
            "Saturday is fine. Tomas will be here from four.",
            "Then please swap the spelt for light rye.",
          ]),
        );
    }
    if (rnd() < 0.3 + w * 0.35) {
      const lines = [...flour]
        .sort(() => rnd() - 0.5)
        .slice(0, 3)
        .map((f) => [`Flour, ${f}, 25 kg`, int(4, 22), 11 + int(0, 60) / 10 + (y - 2003) * 0.7]);
      const no = `M-${++bill}`;
      mail({
        folder: "Inbox/Suppliers",
        from: P.peter,
        to: [P.nora],
        cc: rnd() < 0.5 ? [P.ines] : undefined,
        at: day(y, m, int(25, 28)),
        subject: `Invoice ${no} for ${month}`,
        text: `Dear Nora,\n\nour invoice ${no} for ${month} is attached. It is payable within 30 days.\n\nWith kind regards\nPeter Aldous\nMillbrook Flour Mill`,
        files: [[`Invoice ${no}.pdf`, "application/pdf", await invoice(no, `28 ${month}`, lines)]],
      });
    }
    // The café on the ferry quay, from the autumn of 2003.
    if (y > 2003 || m > 8)
      for (let k = 0; k < Math.round(w * 1.6); k++) {
        if (rnd() > 0.72) continue;
        const [why, wish] = pick(cafe);
        const o = mail({
          folder: "Inbox/Orders",
          from: P.grace,
          to: [P.nora],
          at: day(y, m, int(1, 27)),
          subject: `Order for ${pick(["Saturday", "Friday", "the weekend", "tomorrow", "Monday"])}`,
          text: `Hi Nora,\n\n${why}. Could we have\n\n  ${wish.split(", ").join("\n  ")}\n\n${pick(["I will send somebody with the trolley at half past six.", "Same time as always, at the side door.", "Put it on the monthly bill please."])}\n\nGrace\nIsland Ferry Café`,
        });
        if (rnd() < 0.6)
          answer(
            o,
            P.nora,
            `Hi Grace,\n\n${pick(["yes to all of it. The rolls will still be warm.", "yes, but the rye will be ready at seven, not before.", "of course. I am adding a tray of something new, tell me what they say.", "we can do everything but the scones, the oven is full. Buns instead?"])}\n\nNora`,
          );
      }
    // The bakehouse.
    for (let k = 0; k < Math.round(w * 1.5); k++) {
      if (rnd() > 0.7) continue;
      const test = rnd() < 0.5;
      const t = mail({
        folder: test ? "Inbox/Recipes" : "Inbox",
        from: P.tomas,
        to: [P.nora],
        at: day(y, m, int(1, 27), int(4, 14)),
        subject: test
          ? pick(["Rye, again", "The starter", "Test loaf", "Harbour sour", "Buns"])
          : `Shifts for week ${Math.min(52, (m - 1) * 4 + int(1, 4))}`,
        text: test
          ? `${pick(bake)}\n\n${pick(["Come and taste it before eight.", "I left half of it on your desk.", "I will try again on Thursday.", "Write it down before I change my mind."])}\n\nTomas`
          : `Nora,\n\n${pick(rota)}\n\nTomas`,
        files:
          test && rnd() < 0.16
            ? [[`test-loaf-${y}-${two(m)}.jpg`, "image/jpeg", art[pick(["loaves1", "loaves2", "loaves3"])]]]
            : [],
      });
      if (rnd() < 0.4)
        answer(
          t,
          P.nora,
          pick([
            "That is the one. Keep it.",
            "Agreed. I will tell Marta.",
            "I tasted it. A little less salt and it goes in the shop.",
            "Fine with me, but we cannot be three on a Saturday.",
            "Thank you. I will write it into the book.",
          ]),
        );
    }
    // The books.
    if (rnd() < 0.35 + w * 0.2) {
      const b = mail({
        folder: "Inbox/Accounts",
        from: P.ines,
        to: [P.nora],
        at: day(y, m, int(3, 20)),
        subject: pick([`Books for ${month}`, `Wages for ${month}`, "One question about the books"]),
        text: `Dear Nora,\n\n${pick(books)}\n\nInes`,
        files:
          rnd() < 0.35
            ? [
                [
                  `Takings ${month}.xlsx`,
                  XLSX,
                  xlsx([
                    ["Week", "Bread", "Cakes", "Café and wholesale"],
                    ...[1, 2, 3, 4].map((n) => [
                      `Week ${n}`,
                      int(1400, 3900),
                      int(500, 1500),
                      int(300, 2100),
                    ]),
                  ]),
                ],
              ]
            : [],
      });
      if (rnd() < 0.45)
        answer(
          b,
          P.nora,
          pick([
            "I will bring everything on Thursday.",
            "Signed and in the post.",
            "I paid only one of them. Please ask Peter.",
            "Better than I feared. Thank you, Ines.",
          ]),
        );
    }
    if (rnd() < 0.25 + w * 0.12)
      mail({
        folder: "Inbox/Family",
        from: P.hal,
        to: [P.nora],
        at: day(y, m, int(1, 27), int(17, 21)),
        subject: pick(["Sunday", "Mum says hello", "The old box", "Visiting", "Are you awake?"]),
        text: `${pick(family)}\n\nHal`,
      });
    // The market's newsletter, with pictures that call home. Letterloft does not fetch them.
    if (y >= 2006 && m % 3 === 0)
      mail({
        folder: "Inbox/Quay Market",
        from: P.market,
        to: [P.nora],
        at: day(y, m, 5, 9, 0),
        unread: y > 2009 && rnd() < 0.5,
        subject: `Quay Market news, ${month}`,
        text: `Quay Market news for ${month}. Stalls open at eight. Bread, fish, flowers and music by the harbour.`,
        html: `<table width="600" cellpadding="16" style="font-family:Verdana;font-size:13px;background:#f2f6f7"><tr><td style="background:#2e6f73;color:#ffffff"><h2 style="margin:0">Quay Market news</h2>${month}</td></tr><tr><td><img src="http://pictures.quaymarket.example/header-${y}-${m}.jpg" width="560" height="120" alt="The market in the morning"><p>Dear stallholder,</p><p>${pick(["Stalls open at eight, vans off the quay by half past seven please.", "The harbour wall is being repaired, so row C moves to the car park.", "We had nine hundred visitors last time. Bring more bags than you think."])}</p><p>${pick(["There is live music from ten.", "The fishmonger has asked not to stand next to the florist again.", "Tables can be rented for four a day."])}</p><p><a href="http://track.quaymarket.example/c?id=${y}${m}&amp;to=stalls">Book your stall for the next market</a></p></td></tr></table><img src="http://track.quaymarket.example/open.gif?who=nora" width="1" height="1">`,
      });
  }
  if (art[`market${y}`])
    mail({
      folder: "Inbox/Quay Market",
      from: P.lena,
      to: [P.nora],
      cc: [P.market],
      at: day(y, 5, 9),
      subject: `Poster for the market ${y}`,
      text: `Dear Nora,\n\nhere is the poster for this year. The loaf is yours, of course. The printer needs a yes by Friday.\n\nLena`,
      files: [[`Quay Market poster ${y}.jpg`, "image/jpeg", art[`market${y}`]]],
    });
}
function two(n) {
  return String(n).padStart(2, "0");
}

/* The story ------------------------------------------------------------------ */

const sign = (p, more = "") => `\n\n${first(p)}${more}`;
{
  mail({
    folder: "Inbox/Family",
    from: P.hal,
    to: [P.nora],
    at: day(2003, 4, 14, 19, 12),
    subject: "Your first letter at the new address",
    text: `Nora,\n\nis this thing working? If you can read this, the bakery is on the internet and Grandad is turning in his grave.\n\nGood luck for tomorrow. Sell every last roll.${sign(P.hal)}`,
  });
  const lease = mail({
    folder: "Inbox/Premises",
    from: P.council,
    to: [P.nora],
    at: day(2003, 5, 6, 10, 2),
    subject: "Permission for a food business, 14 Harbour Street",
    text: "Dear Ms Whitfield,\n\nthe permission for a bakery at 14 Harbour Street is granted. The conditions are in the attached document. An officer will visit within three months.\n\nLicensing\nPort Ellery Council",
    files: [
      [
        "Permission 14 Harbour Street.pdf",
        "application/pdf",
        await pdf(
          "<h1>Port Ellery Council</h1><p>Permission for a food business</p><p>Premises: 14 Harbour Street. Holder: Nora Whitfield.</p><p>1. Deliveries are allowed from 05:00 to 07:30.</p><p>2. The chimney must be swept twice a year.</p><p>3. Flour is to be stored at least 30 cm above the floor.</p>",
        ),
      ],
    ],
  });
  answer(lease, P.nora, "Thank you. We open on Thursday and you are welcome to a loaf.\n\nNora Whitfield");
}
{
  mail({
    folder: "Inbox/Premises",
    from: P.ovens,
    to: [P.nora],
    at: day(2006, 2, 7, 11, 20),
    subject: "Your enquiry: deck oven with three decks",
    text: "Dear Ms Whitfield,\n\nour offer for the three deck oven is attached. Delivery takes nine weeks. The floor has to carry 1,400 kg, so please have a builder look at it before you sign.\n\nDahl Ovens",
    files: [
      [
        "Offer deck oven.docx",
        DOCX,
        docx([
          "Offer 0207",
          "Deck oven, three decks, stone hearths",
          "Price: 18,400 delivered and connected",
          "Weight: 1,400 kg. The floor must be checked by a builder.",
          "Guarantee: five years on the hearths, two years on the burner",
        ]),
      ],
    ],
  });
  const ask = mail({
    folder: "Sent",
    from: P.nora,
    to: [P.samir],
    cc: [P.tomas],
    at: day(2006, 2, 8, 7, 41),
    subject: "Will the floor carry an oven?",
    text: `Samir,\n\nthe oven we want weighs 1,400 kg. It would stand where the old store is now. Will the floor hold, or do we bake in the cellar by Easter?${sign(P.nora)}`,
    files: [["Ground floor.png", "image/png", art.plan1]],
  });
  const s = answer(
    ask,
    P.samir,
    "Not as it is. The joists are from 1920 and two of them are soup. If I put in a steel beam and four piers it will carry a church.\n\nFive days of work, and you have to close for two of them.\n\nSamir",
    { folder: "Inbox/Premises", hours: 9 },
  );
  const t = answer(
    s,
    P.tomas,
    "Close on a Monday and Tuesday. I will bake at my cousin's for the café.\n\nTomas",
    { folder: "Inbox/Premises", hours: 2, to: [P.nora, P.samir] },
  );
  answer(t, P.nora, "Then we do it. Samir, start on 13 March please. I have signed the offer.\n\nNora", {
    hours: 3,
    to: [P.samir, P.tomas],
  });
  mail({
    folder: "Inbox",
    from: P.tomas,
    to: [P.nora],
    at: day(2006, 4, 19, 5, 3),
    subject: "First bread from the new oven",
    text: "Nora, wake up and come down.\n\nEvery loaf stands up straight. I drew you a picture because the camera is broken again. No, Lena drew it.\n\nTomas",
    files: [["first-bread.jpg", "image/jpeg", art.loaves2]],
  });
}
{
  const l = mail({
    folder: "Inbox/Premises",
    from: P.lena,
    to: [P.nora],
    at: day(2007, 9, 12, 15, 30),
    subject: "The shop front, two ways",
    text: "Dear Nora,\n\nthe red awning is louder, the blue one is kinder to the harbour. I would take the blue. The three bread labels are attached too.\n\nLena Voss",
    html: `<div style="font-family:Georgia;font-size:15px"><p>Dear Nora,</p><p>the red awning is louder, the blue one is kinder to the harbour. I would take the blue.</p><p><img src="cid:blue.jpg" width="520"></p><p>The bread labels are attached too. The rye is my favourite.</p><p>Lena Voss</p></div>`,
    inline: [["blue.jpg", "image/jpeg", art.front2]],
    files: [
      ["shop front red.jpg", "image/jpeg", art.front1],
      ["label dark rye.jpg", "image/jpeg", art.rye],
      ["label harbour sour.jpg", "image/jpeg", art.sour],
      ["label stollen.jpg", "image/jpeg", art.stollen],
    ],
  });
  answer(
    l,
    P.nora,
    "Dear Lena,\n\nblue. Tomas wanted red, so he is not to know that I had a choice. The labels are lovely, we take all three.\n\nNora",
  );
}
{
  const rent = mail({
    folder: "Inbox/Premises",
    from: P.samir,
    to: [P.nora],
    at: day(2008, 6, 3, 12, 15),
    flag: true,
    subject: "The new lease for 14 Harbour Street",
    text: "Nora,\n\nas you know I bought the building from old Mr Pell. The new lease is attached. I kept the rent as it was for two years, after that it follows the index. Clause 7 is about the chimney, please read it.\n\nSamir",
    files: [
      [
        "Lease 14 Harbour Street.docx",
        DOCX,
        docx([
          "Lease for 14 Harbour Street",
          "Between Samir Haddad and Nora Whitfield",
          "1. The lease runs for ten years from 1 July 2008.",
          "2. The rent is 1,150 a month. It stays the same until 30 June 2010.",
          "3. After that the rent follows the consumer price index, once a year.",
          "7. The tenant has the chimney swept twice a year and keeps the receipts.",
          "9. Either side can end the lease with twelve months of notice.",
        ]),
      ],
    ],
  });
  const n = answer(
    rent,
    P.nora,
    "Samir,\n\nthank you for the two years. Can clause 9 be twelve months for you and six for me? The oven stays with the bakery, please write that down as well.\n\nNora",
    { hours: 26 },
  );
  const k = answer(
    n,
    P.samir,
    "Six months for you is fine. The oven is yours, it is in the new version as clause 10. Who else would carry it out?\n\nSamir",
    {
      folder: "Inbox/Premises",
      hours: 20,
      more: {
        files: [
          [
            "Lease 14 Harbour Street, second version.docx",
            DOCX,
            docx([
              "Lease for 14 Harbour Street, second version",
              "1. The lease runs for ten years from 1 July 2008.",
              "2. The rent is 1,150 a month until 30 June 2010.",
              "9. The landlord can end the lease with twelve months of notice, the tenant with six.",
              "10. The deck oven belongs to the tenant.",
            ]),
          ],
        ],
      },
    },
  );
  const i = answer(
    k,
    P.ines,
    "I read both versions. The second one is fair. Sign it, and keep a copy that is not in the bakery.\n\nInes",
    { folder: "Inbox/Premises", to: [P.nora], hours: 18 },
  );
  answer(i, P.nora, "Signed. The copy is with Hal, under the order books.\n\nNora", { hours: 4 });
}
{
  const station = mail({
    folder: "Sent",
    from: P.nora,
    to: [P.tomas, P.ines, P.samir],
    at: day(2010, 1, 11, 20, 44),
    subject: "A second shop at the station?",
    text: "All,\n\nthe old waiting room at the station is to let. 175 square metres, a chimney that works, and two thousand people walk past every morning.\n\nI know what you will say, Ines. Say it anyway.\n\nNora",
    files: [["Station plan.png", "image/png", art.plan2]],
  });
  const a = answer(
    station,
    P.ines,
    "It costs 38,000 before you sell one roll. You have 21,000. If the café keeps ordering as it does and the bank is in a good mood, it pays for itself in three years.\n\nI attach the numbers. I am not saying no.\n\nInes",
    {
      folder: "Inbox/Station",
      more: {
        files: [
          [
            "Station, three years.xlsx",
            XLSX,
            xlsx([
              ["", "2010", "2011", "2012"],
              ["Takings", 61000, 118000, 131000],
              ["Flour and butter", 17000, 32000, 35000],
              ["Wages", 34000, 58000, 60000],
              ["Rent", 9600, 14400, 14400],
              ["Left over", 400, 13600, 21600],
            ]),
          ],
        ],
      },
      hours: 13,
    },
  );
  const b = answer(
    a,
    P.tomas,
    "Two thousand people and no bread. Of course we do it. I know a baker for the station, she is better than I am, but do not tell her.\n\nTomas",
    { folder: "Inbox/Station", to: [P.nora, P.ines, P.samir], hours: 3 },
  );
  const c = answer(
    b,
    P.samir,
    "The chimney is good, I climbed up. The floor is stone. You can be open by the first of June if the council signs in time.\n\nSamir",
    { folder: "Inbox/Station", to: [P.nora, P.ines, P.tomas], hours: 22 },
  );
  answer(
    c,
    P.nora,
    "Then we have a second shop. It will be called The Station Oven.\n\nI am going to lie down now.\n\nNora",
    { to: [P.tomas, P.ines, P.samir], hours: 5 },
  );
  mail({
    folder: "Inbox/Station",
    from: P.lena,
    to: [P.nora],
    at: day(2010, 3, 22, 16, 5),
    subject: "The Station Oven, a sketch",
    text: "Dear Nora,\n\ngreen for the station, so that nobody thinks you were bought by the harbour. The awning is the colour of the crust.\n\nLena",
    files: [["Station Oven.jpg", "image/jpeg", art.front3]],
  });
  mail({
    folder: "Inbox/Station",
    from: P.council,
    to: [P.nora],
    at: day(2010, 5, 17, 9, 40),
    subject: "Permission for a food business, station waiting room",
    text: "Dear Ms Whitfield,\n\nthe permission is granted. Tables outside need a separate form.\n\nLicensing\nPort Ellery Council",
  });
  mail({
    folder: "Inbox/Station",
    from: P.tomas,
    to: [P.nora],
    at: day(2010, 6, 1, 9, 12),
    subject: "Sold out",
    text: "It is ten past nine and there is no bread left at the station. A man bought the display loaf. It was made of salt dough.\n\nTomas",
  });
}
{
  const flood = mail({
    folder: "Inbox",
    from: P.tomas,
    to: [P.nora],
    at: day(2012, 11, 25, 4, 26),
    flag: true,
    subject: "Water in the bakery",
    text: "Nora, the harbour came over the wall at three. The yard is under water and it is at the second step of the store. I am carrying flour upstairs. Bring boots.\n\nTomas",
  });
  const a = answer(flood, P.nora, "On my way. Leave the flour and switch the oven off at the box.\n\nNora", {
    hours: 0,
  });
  a.at = flood.at + 4 * 60_000;
  mail({
    folder: "Sent",
    from: P.nora,
    to: [P.grace, P.peter, P.ines, P.samir],
    at: day(2012, 11, 25, 9, 31),
    subject: "Harbour Street is closed until the water is out",
    text: "Dear all,\n\nthe flood took eleven sacks of flour, the mixer and the shop floor. The oven is dry. Nobody is hurt.\n\nThe Station Oven bakes for both shops from tomorrow. Grace, your order will come at seven instead of six.\n\nNora",
  });
  mail({
    folder: "Inbox/Suppliers",
    from: P.peter,
    to: [P.nora],
    at: day(2012, 11, 25, 11, 2),
    subject: "Eleven sacks",
    text: "Nora,\n\neleven sacks are on the van. There will be no invoice for these. My father sold flour to your grandfather and he would come back and haunt me.\n\nPeter",
  });
  mail({
    folder: "Inbox/Premises",
    from: P.samir,
    to: [P.nora],
    at: day(2012, 11, 27, 18, 20),
    subject: "What the water did",
    text: "The floor has to come out. The steel beam from 2006 held, I told you it would carry a church. Three weeks, open again before Christmas. The insurance needs the list, I started one.\n\nSamir",
    files: [
      [
        "Flood damage.xlsx",
        XLSX,
        xlsx([
          ["Item", "Cost"],
          ["Shop floor", 4200],
          ["Mixer", 2650],
          ["Flour, eleven sacks", 210],
          ["Electrics", 1380],
          ["Door to the yard", 540],
        ]),
      ],
    ],
  });
  mail({
    folder: "Inbox/Orders",
    from: P.grace,
    to: [P.nora],
    at: day(2012, 12, 15, 8, 8),
    subject: "You are open!",
    text: "I saw the light from the first boat and the whole deck cheered. Forty rolls please, and one of everything.\n\nGrace",
  });
}
mail({
  folder: "Junk",
  from: ["Accounts Department", "payment@invoice-center.example"],
  to: [P.nora],
  at: day(2009, 10, 2, 3, 17),
  unread: true,
  subject: "Your invoice is overdue, open now",
  text: "Your payment is late. Open the attached invoice at once or your account will be closed.",
  html: '<p>Your payment is <b>late</b>. Open the attached invoice at once or your account will be closed.</p><p><a href="http://203.0.113.9/login">https://www.portellerybank.example/secure</a></p><script>document.title="nothing in this letter can run"</script>',
  files: [
    [
      "Invoice.pdf.exe",
      "application/octet-stream",
      Buffer.from("MZ This is not a program. It shows how Letterloft marks a risky attachment."),
    ],
  ],
});
{
  const m = mail({
    folder: "Sent",
    from: P.nora,
    to: [P.tomas, P.ines, P.grace, P.lena, P.samir, P.hal],
    at: day(2013, 4, 15, 18, 0),
    subject: "Ten years",
    text: "Dear all,\n\nten years ago today I sold thirty-one loaves and cried in the store room. Yesterday the two shops sold nine hundred.\n\nCome on Sunday at three. There will be cake, and Tomas has promised not to talk about water content.\n\nNora",
  });
  answer(m, P.tomas, "I promised to try.\n\nTomas", { hours: 1 });
  answer(m, P.lena, "I will bring the very first sketch of the sign. It is terrible.\n\nLena", { hours: 14 });
  answer(m, P.hal, "Thirty-two. I bought one and gave it to a seagull.\n\nHal", {
    hours: 2,
    folder: "Inbox/Family",
  });
}
mail({
  folder: "Inbox/Recipes",
  from: P.hal,
  to: [P.nora],
  at: day(2011, 2, 20, 18, 33),
  subject: "Grandad's rye",
  text: "Found it, on the back of the order book for March 1961.\n\n3 pounds of rye, 1 of white. A pint and a half of water, as warm as your hand. Salt, a fist. Yesterday's dough, the size of a cap.\n\nLeave it until the late boat is in. Bake it dark, darker than you dare.\n\nHal",
});
mail({
  folder: "Sent",
  from: P.nora,
  to: [P.hal],
  at: day(2014, 9, 26, 20, 15),
  subject: "Moving the mail",
  text: "Hal,\n\nwe are changing to a new mail system on Monday, so this is the last letter in the old box. I am keeping the archive. Twelve years of flour, floods and you.\n\nNora",
});
{
  // The back wall: one letter is lost, and one quote does not say what the letter said.
  const wall = mail({
    folder: "Inbox/Premises",
    from: P.samir,
    to: [P.nora],
    at: day(2010, 6, 14, 9, 20),
    subject: "Rent from July",
    text: "Nora,\n\nthe index went up a little, so the rent is 1,174 a month from 1 July. The wall at the back is mine to repair, I will see to it before the winter.\n\nSamir",
  });
  answer(
    wall,
    P.nora,
    "Fine with the rent, and glad about the wall. The rain comes in behind the shelves.\n\nNora",
    { hours: 5 },
  );
  const bill = mail({
    folder: "Inbox/Premises",
    from: P.samir,
    to: [P.nora],
    at: day(2011, 10, 3, 14, 5),
    subject: "The back wall",
    text: "Nora,\n\nthe repair of the back wall came to 3,800 and is paid. I suggest that each of us carries half of it. You can send me your 1,900 by the end of November.\n\nSamir",
    lost: true,
  });
  answer(
    bill,
    P.nora,
    "Samir,\n\nI am surprised. In June last year you wrote that the wall is yours to repair. Please look it up before we talk about halves.\n\nNora",
    { hours: 20 },
  );
  const claim = answer(
    wall,
    P.samir,
    "Nora,\n\nI did look it up. This is what I wrote, so I was being kind with the half.\n\nSamir",
    {
      hours: 11474,
      quoted: wall.text.replace(
        "is mine to repair, I will see to it",
        "is yours to repair, please see to it",
      ),
    },
  );
  const no = answer(
    claim,
    P.nora,
    "Samir,\n\nthat is not the letter I have. Mine says that the wall is yours, and that you would see to it. I print my mail. Shall I bring the page?\n\nNora",
    { hours: 3, more: { lost: true } },
  );
  answer(
    no,
    P.samir,
    "No need for the page. I pay for the wall. Is there any of the dark rye left?\n\nSamir",
    { hours: 15 },
  );
}
/* A few more letters that were lost, but not without a trace. */
for (const [who, year] of [
  ["grace", 2007],
  ["peter", 2008],
  ["tomas", 2012],
]) {
  const answered = new Set(letters.flatMap((m) => m.chain.slice(-1)));
  const m = letters.find(
    (x) => x.from === P[who] && new Date(x.at).getUTCFullYear() === year && answered.has(x.id),
  );
  if (m) m.lost = true;
}
await browser.close();

/* An old backup keeps some letters a second time, for the Copies view. */
const twice = letters.filter((m) => m.folder === "Inbox/Premises" && m.at < Date.UTC(2009, 0, 1)).slice(0, 9);
for (const m of twice) letters.push({ ...m, folder: "Backup from 2009" });

letters.sort((a, b) => a.at - b.at);
letters.forEach((m, i) => {
  // Kept aside, so that tests can tell whether exactly these are missed.
  const dir = m.lost ? `${out}-lost` : resolve(out, m.folder);
  mkdirSync(dir, { recursive: true });
  writeFileSync(resolve(dir, `${String(i).padStart(5, "0")}.eml`), m.raw);
});
const years = {};
for (const m of letters)
  years[new Date(m.at).getUTCFullYear()] = (years[new Date(m.at).getUTCFullYear()] ?? 0) + 1;
console.log(letters.length, "letters", years);

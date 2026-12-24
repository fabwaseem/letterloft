// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { describe, expect, it } from "vitest";
import * as f from "./format";

describe("dates", () => {
  const at = Date.UTC(2011, 9, 3, 23, 30) / 1000;
  it("shows the clock of the writer, not of this PC", () => {
    expect(f.longDate(at, 0)).toBe("Monday 3 October 2011, 23:30");
    expect(f.longDate(at, 60)).toBe("Tuesday 4 October 2011, 00:30");
    expect(f.shortDate(at, -300)).toBe("3 Oct 2011");
  });
  it("names odd zones and letters without a date", () => {
    expect(f.zoneName(-210)).toBe("UTC-03:30");
    expect(f.zoneName(345)).toBe("UTC+05:45");
    expect(f.zoneName(null)).toBe("");
    expect(f.shortDate(null)).toBe("No date");
  });
  it("handles years before 1970", () => expect(f.shortDate(-86400, 0)).toBe("31 Dec 1969"));
});

describe("links that pretend", () => {
  it("lets honest links pass", () => {
    expect(f.linkTrick("Our site", "https://example.com/a")).toBeNull();
    expect(f.linkTrick("www.example.com", "https://shop.example.com")).toBeNull();
    expect(f.linkTrick("write to us", "mailto:a@example.com")).toBeNull();
  });
  it("names the trick", () => {
    expect(f.linkTrick("www.bank.example", "https://evil.example/x")).toContain("goes to evil.example");
    expect(f.linkTrick("Pay", "http://203.0.113.9/p")).toContain("bare number");
    expect(f.linkTrick("Pay", "https://bank.example@evil.example")).toContain("@ sign");
    expect(f.linkTrick("Pay", "https://xn--bnk-0qa.example")).toContain("foreign letters");
    expect(f.linkTrick("Pay", "nonsense")).toContain("not written correctly");
  });
});

describe("search filters", () => {
  it("adds, replaces and removes one filter", () => {
    expect(f.withFilter("rye", "from", "Nora Whitfield")).toBe('rye from:"Nora Whitfield"');
    expect(f.withFilter('rye from:"Nora Whitfield" year:2010', "from", "grace")).toBe(
      "rye year:2010 from:grace",
    );
    expect(f.withFilter("from:grace", "from", null)).toBe("");
  });
  it("cannot be broken by quotes in a name", () => expect(f.quoted('a "b" c')).toBe('"a b c"'));
});

describe("stacks", () => {
  it("keeps small years visible and never passes the limit", () => {
    expect(f.sheets(0, 1_000_000, 22)).toBe(0);
    expect(f.sheets(1, 1_000_000, 22)).toBe(1);
    expect(f.sheets(1_000_000, 1_000_000, 22)).toBe(22);
  });
  it("draws the same stack each time", () => {
    expect(f.jitter(7)).toBe(f.jitter(7));
    for (let i = 0; i < 100; i++) expect(f.jitter(i)).toBeGreaterThanOrEqual(0);
  });
});

it("counts and sizes read naturally", () => {
  expect([f.plural(1, "letter"), f.plural(1061, "letter"), f.plural(2, "copy", "copies")]).toEqual([
    "1 letter",
    "1,061 letters",
    "2 copies",
  ]);
  expect([f.size(900), f.size(20_704), f.size(4_135_777), f.size(21 * 1024 ** 3)]).toEqual([
    "900 B",
    "20 KB",
    "3.9 MB",
    "21.0 GB",
  ]);
});

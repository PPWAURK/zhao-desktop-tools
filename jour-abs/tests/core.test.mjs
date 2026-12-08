import test from "node:test";
import assert from "node:assert/strict";
import { JourAbs, makeWorkbook, addSummaryTab } from "./helpers.mjs";

const OCT = { first: "2026-10-01", last: "2026-10-31" };
const SEP = { first: "2026-09-01", last: "2026-09-30" };

function octWorkbook(employees) {
  return makeWorkbook({ ...OCT, employees });
}

test("flags days where the shifts of one day add up to 9 hours or more", () => {
  // Arrange: two shifts on the same day (5 + 4.5 = 9.5 h), and a day of exactly 9 h (flagged)
  const wb = octWorkbook([
    { name: "Paul MARTIN", prime: 0, weeks: [{ no: 42, days: [
      ["Lundi 12 octobre", 5], ["Lundi 12 octobre", 4.5],
      ["Mardi 13 octobre", 9],
      ["Mercredi 14 octobre", 4], ["Mercredi 14 octobre", 6.25],
    ] }] },
  ]);

  // Act
  const res = JourAbs.processWorkbook(wb);

  // Assert
  assert.deepEqual(
    res.longDays.map((d) => [d.name, new Date(d.date).toISOString().slice(0, 10), d.hours]),
    [["Paul MARTIN", "2026-10-12", 9.5], ["Paul MARTIN", "2026-10-13", 9], ["Paul MARTIN", "2026-10-14", 10.25]],
  );
});

test("a day summing to exactly 9 h from rounded shifts is flagged", () => {
  // 3.83 + 5.17 is 9 within rounding (floating point gives 8.999999…)
  const wb = octWorkbook([
    { name: "Ines ROBERT", prime: 0, weeks: [{ no: 42, days: [["Jeudi 15 octobre", 3.83], ["Jeudi 15 octobre", 5.17]] }] },
  ]);

  assert.deepEqual(JourAbs.processWorkbook(wb).longDays.map((d) => d.hours), [9]);
});

test("ignores long days that belong to the neighbouring month", () => {
  // Week 44 runs from 26 Oct to 1 Nov: 1 November is outside the October period
  const wb = octWorkbook([
    { name: "Sam LAURENT", prime: 0, weeks: [{ no: 44, days: [
      ["Samedi 31 octobre", 10], ["Dimanche 1 novembre", 11],
    ] }] },
  ]);

  const res = JourAbs.processWorkbook(wb);

  assert.equal(res.longDays.length, 1);
  assert.equal(new Date(res.longDays[0].date).toISOString().slice(0, 10), "2026-10-31");
});

test("a double-booked slot is counted once, keeping the shorter shift", () => {
  // Same evening slot planned twice: only EC + Mo (4.75 h) counts -> 4 + 4.75 = 8.75 h, not 14 h
  const wb = octWorkbook([
    { name: "Alex MOREAU", prime: 0, weeks: [{ no: 44, days: [
      ["Lundi 26 octobre", 4, "10h30", "15h00", "EC + Mo"],
      ["Lundi 26 octobre", 5.25, "18h00", "23h15", "EF+Riz"],
      ["Lundi 26 octobre", 4.75, "18h00", "23h15", "EC + Mo"],
    ] }] },
  ]);

  const res = JourAbs.processWorkbook(wb);

  assert.deepEqual(res.longDays, []);
  assert.deepEqual(res.duplicateShifts.map((d) => [d.name, d.poste, d.start, d.end, d.hours, d.dayHours, d.exportHours]),
    [["Alex MOREAU", "EF+Riz", "18h00", "23h15", 5.25, 8.75, 14]]);
});

test("a day still at 9 h or more after removing a duplicate stays flagged", () => {
  const wb = octWorkbook([
    { name: "Lea BERNARD", prime: 0, weeks: [{ no: 42, days: [
      ["Lundi 12 octobre", 5.5, "10h00", "16h00", "Salle"],
      ["Lundi 12 octobre", 4.5, "18h00", "23h00", "Salle"],
      ["Lundi 12 octobre", 4, "18h30", "23h00", "Bar"],
    ] }] },
  ]);

  const [day] = JourAbs.processWorkbook(wb).longDays;

  assert.deepEqual([day.hours, day.exportHours, day.overlap], [9.5, 14, true]);
});

test("a small partial overlap keeps both shifts and is only marked", () => {
  // 10h-15h and 14h30-20h overlap 30 min (< half of the shorter shift): both count
  const wb = octWorkbook([
    { name: "Sam LAURENT", prime: 0, weeks: [{ no: 42, days: [
      ["Mardi 13 octobre", 5, "10h00", "15h00"], ["Mardi 13 octobre", 5.5, "14h30", "20h00"],
    ] }] },
  ]);

  const res = JourAbs.processWorkbook(wb);

  assert.deepEqual(res.longDays.map((d) => [d.hours, d.exportHours, d.overlap]), [[10.5, 10.5, true]]);
  assert.deepEqual(res.duplicateShifts, []);
});

test("duplicates are listed even when the day stays under 9 hours", () => {
  const wb = octWorkbook([
    { name: "Nina DURAND", prime: 0, weeks: [{ no: 42, days: [
      ["Dimanche 18 octobre", 3.5, "19h30", "23h00", "Présence"], ["Dimanche 18 octobre", 3, "19h30", "23h00", "Serveur A"],
    ] }] },
  ]);

  const res = JourAbs.processWorkbook(wb);

  assert.deepEqual(res.longDays, []);
  assert.deepEqual(res.duplicateShifts.map((d) => [d.poste, d.hours, d.dayHours]), [["Présence", 3.5, 3]]);
});

test("a shift ending exactly when the next starts is not an overlap", () => {
  const wb = octWorkbook([
    { name: "A B", prime: 0, weeks: [{ no: 42, days: [
      ["Lundi 12 octobre", 5, "10h00", "15h00"], ["Lundi 12 octobre", 5, "15h00", "20h00"],
    ] }] },
  ]);

  assert.equal(JourAbs.processWorkbook(wb).longDays[0].overlap, false);
});

test("returns no long days when everybody works less than 9 hours", () => {
  const wb = octWorkbook([
    { name: "Ines ROBERT", prime: 100, weeks: [{ no: 41, days: [["Samedi 10 octobre", 8.75]] }] },
  ]);

  assert.deepEqual(JourAbs.processWorkbook(wb).longDays, []);
});

test("reads the prime of each employee from the Total row", () => {
  const wb = octWorkbook([
    { name: "Paul MARTIN", prime: 350, weeks: [] },
    { name: "Eva GARNIER", prime: undefined, weeks: [] },
  ]);

  const summary = JourAbs.readSummary(wb);

  assert.deepEqual(summary.primes, [
    { name: "Paul MARTIN", prime: 350 },
    { name: "Eva GARNIER", prime: 0 },
  ]);
  assert.equal(new Date(summary.period.first).toISOString().slice(0, 10), "2026-10-01");
});

test("reads primes written as text and reports unreadable ones as null", () => {
  const wb = octWorkbook([
    { name: "Paul MARTIN", prime: "1 250,50 €", weeks: [] },
    { name: "Lea BERNARD", prime: "300", weeks: [] },
    { name: "Hugo PETIT", prime: { formula: "AA1+AA2" }, weeks: [] }, // formula without cached result
    { name: "Ines ROBERT", prime: "Aucune prime", weeks: [] },
  ]);

  const primes = JourAbs.readSummary(wb).primes;

  assert.deepEqual(primes.map((p) => p.prime), [1250.5, 300, null, null]);
});

test("unreadable primes are never flagged and are listed separately", () => {
  const current = [{ name: "Paul MARTIN", prime: null }, { name: "Lea BERNARD", prime: 400 }];
  const previous = [{ name: "Lea BERNARD", prime: null }];

  assert.deepEqual(JourAbs.primeIncreases(current, previous), []);
  assert.deepEqual(JourAbs.unreadablePrimes(current, previous), ["Paul MARTIN", "Lea BERNARD (mois précédent)"]);
});

test("falls back to column AA when the prime header is missing", () => {
  const wb = octWorkbook([{ name: "Paul MARTIN", prime: 320, weeks: [] }]);
  wb.getWorksheet("Fiche employés").getCell(4, 27).value = null; // remove header

  assert.equal(JourAbs.readSummary(wb).primes[0].prime, 320);
});

test("recognises December -> January as consecutive months", () => {
  const dec = JourAbs.readSummary(makeWorkbook({ first: "2026-12-01", last: "2026-12-31", employees: [{ name: "A B", prime: 0 }] })).period;
  const jan = JourAbs.readSummary(makeWorkbook({ first: "2027-01-01", last: "2027-01-31", employees: [{ name: "A B", prime: 0 }] })).period;

  assert.equal(JourAbs.isPreviousMonth(dec, jan), true);
});

test("readSummary does not modify the workbook", () => {
  const wb = octWorkbook([{ name: "Ines ROBERT", prime: 100, weeks: [{ no: 41, days: [["Samedi 10 octobre", 6]] }] }]);

  JourAbs.readSummary(wb);

  assert.equal(wb.getWorksheet("Fiche employés").getCell(6, 32).value, null);
});

test("lists primes above 250 € that increased since last month", () => {
  const current = [
    { name: "Paul MARTIN", prime: 350 }, // 250 -> 350: flagged
    { name: "Lea BERNARD", prime: 600 }, // unchanged: not flagged
    { name: "Hugo PETIT", prime: 150 }, // decreased: not flagged
    { name: "Ines ROBERT", prime: 200 }, // increased but not above 250
    { name: "Tom RICHARD", prime: 250 }, // exactly 250 is not "above"
    { name: "Nina DURAND", prime: 300 }, // absent last month: flagged as new
  ];
  const previous = [
    { name: "Paul MARTIN", prime: 250 },
    { name: "Lea BERNARD", prime: 600 },
    { name: "Hugo PETIT", prime: 250 },
    { name: "Ines ROBERT", prime: 100 },
    { name: "Tom RICHARD", prime: 0 },
  ];

  const rows = JourAbs.primeIncreases(current, previous);

  assert.deepEqual(rows, [
    { name: "Paul MARTIN", prime: 350, previous: 250, increase: 100 },
    { name: "Nina DURAND", prime: 300, previous: null, increase: 300 },
  ]);
});

test("matches employees across months ignoring case, accents and extra spaces", () => {
  const rows = JourAbs.primeIncreases(
    [{ name: "Zoé  MARTIN ", prime: 400 }],
    [{ name: "zoe martin", prime: 400 }],
  );

  assert.deepEqual(rows, []);
});

test("recognises when one period is the month just before another", () => {
  const sep = JourAbs.readSummary(makeWorkbook({ ...SEP, employees: [{ name: "A B", prime: 0 }] })).period;
  const oct = JourAbs.readSummary(makeWorkbook({ ...OCT, employees: [{ name: "A B", prime: 0 }] })).period;

  assert.equal(JourAbs.isPreviousMonth(sep, oct), true);
  assert.equal(JourAbs.isPreviousMonth(oct, sep), false);
  assert.equal(JourAbs.isPreviousMonth(oct, oct), false);
});

test("JOUR ABS output is unchanged by the new checks", () => {
  const wb = octWorkbook([
    { name: "Alex MOREAU", prime: 150, weeks: [{ no: 42, days: [
      ["Lundi 12 octobre", 5], ["Mardi 13 octobre", 3], ["Mercredi 14 octobre", 1],
    ] }] },
  ]);

  const res = JourAbs.processWorkbook(wb);
  const ws = wb.getWorksheet("Fiche employés");

  assert.equal(res.employees, 1);
  assert.equal(ws.getCell(6, 32).value, 5 - 1.5); // JOUR ABS of week 42
  assert.equal(res.report[0].ruleDays, 1.5);
});

// Value of the JOUR ABS column (AF) for every "Semaine" row, in sheet order.
function weekAbs(wb) {
  const ws = wb.getWorksheet("Fiche employés");
  const out = [];
  for (let r = 1; r <= ws.rowCount; r++) {
    if (String(ws.getCell(r, 1).value || "").startsWith("Semaine")) out.push(ws.getCell(r, 32).value ?? null);
  }
  return out;
}

const FULL_WEEK = ["Lundi 5 octobre", "Mardi 6 octobre", "Mercredi 7 octobre", "Jeudi 8 octobre", "Vendredi 9 octobre"]
  .map((label) => [label, 8]);

test("a CDI week without any planning row counts 5 JOUR ABS", () => {
  const wb = octWorkbook([
    { name: "Paul MARTIN", weeks: [{ no: 41, days: FULL_WEEK }, { no: 42, days: [] }] },
  ]);

  JourAbs.processWorkbook(wb);

  assert.deepEqual(weekAbs(wb), [0, 5]);
  const total = wb.getWorksheet("Fiche employés").getCell(5, 32).value;
  assert.equal(total.result, 5);
});

test("a CDD of exactly 35 h with an empty week counts 5 JOUR ABS", () => {
  const wb = octWorkbook([
    { name: "Lea BERNARD", weeks: [{ no: 41, contract: "CDD", volume: 35, days: FULL_WEEK },
      { no: 42, contract: "CDD", volume: 35, days: [] }] },
  ]);

  JourAbs.processWorkbook(wb);

  assert.deepEqual(weekAbs(wb), [0, 5]);
});

test("empty weeks stay blank without contract, for Extra and for contracts under 35 h", () => {
  const wb = octWorkbook([
    { name: "Hugo PETIT", weeks: [{ no: 41, days: FULL_WEEK }, { no: 42, contract: "Aucun contrat", days: [] },
      { no: 43, contract: "Extra", days: [] }, { no: 44, volume: 24, days: [] }] },
  ]);

  JourAbs.processWorkbook(wb);

  assert.deepEqual(weekAbs(wb), [0, null, null, null]);
});

test("someone without any worked hour in the month gets no JOUR ABS for empty weeks", () => {
  const wb = octWorkbook([
    { name: "Ines ROBERT", weeks: [{ no: 41, days: [] }, { no: 42, days: [] }] },
  ]);

  JourAbs.processWorkbook(wb);

  assert.deepEqual(weekAbs(wb), [null, null]);
});

test("an empty week belonging to the neighbouring month stays blank", () => {
  // Week 40 has only 3 days in September (28-30): it counts for October
  const wb = makeWorkbook({ ...SEP, employees: [
    { name: "Tom RICHARD", weeks: [{ no: 39, days: [["Lundi 21 septembre", 8]] }, { no: 40, days: [] }] },
  ] });

  JourAbs.processWorkbook(wb);

  assert.deepEqual(weekAbs(wb), [4, null]);
});

test("an empty week across two months counts in the month holding 4 or more of its days", () => {
  // Week 40 = 28 Sep - 4 Oct (4 days in October); week 44 = 26 Oct - 1 Nov (6 days in October)
  const wb = octWorkbook([
    { name: "Nina DURAND", weeks: [{ no: 40, days: [] }, { no: 41, days: FULL_WEEK }, { no: 44, days: [] }] },
  ]);

  JourAbs.processWorkbook(wb);

  assert.deepEqual(weekAbs(wb), [5, 0, 5]);
});

test("an empty last week without a 'Semaine' label follows the same rule", () => {
  // Real exports leave the label of the last week row empty: its number follows the previous one
  const wb = octWorkbook([
    { name: "Sam LAURENT", weeks: [{ no: 43, days: [["Lundi 19 octobre", 8]] }, { no: 44, days: [] }] },
  ]);
  const ws = wb.getWorksheet("Fiche employés");
  ws.getCell(8, 1).value = null;

  JourAbs.processWorkbook(wb);

  assert.equal(ws.getCell(8, 32).value, 5);
});

test("report rows carry the same JOUR ABS totals as the Excel file", () => {
  const wb = octWorkbook([
    { name: "Paul MARTIN", weeks: [
      { no: 41, days: [["Lundi 5 octobre", 8], ["Mardi 6 octobre", 3]] }, // 1 + 0.5 days -> 3.5 absent
      { no: 42, days: ["Lundi 12", "Mardi 13", "Mercredi 14", "Jeudi 15", "Vendredi 16", "Samedi 17", "Dimanche 18"]
        .map((d) => [`${d} octobre`, 8]) }, // 7 days -> 2 extra
    ] },
  ]);

  const [row] = JourAbs.processWorkbook(wb).report;

  const ws = wb.getWorksheet("Fiche employés");
  const written = [32, 33, 34].map((col) => ws.getCell(5, col).value.result ?? 0); // ExcelJS omits 0 on read
  assert.deepEqual([row.jourAbs, row.joursEnPlus, row.net], [1.5, 0, 1.5]); // 3.5 absent - 2 extra
  assert.deepEqual(written, [1.5, 0, 1.5]);
  assert.equal(row.reason, "ok");
});

test("report rows tell the contract and why JOUR ABS is not calculated", () => {
  const wb = makeWorkbook({ ...SEP, employees: [
    { name: "A", weeks: [{ no: 39, days: [] }] },
    { name: "B", weeks: [{ no: 39, contract: "Aucun contrat", days: [["Lundi 21 septembre", 8]] }] },
    { name: "C", weeks: [{ no: 39, volume: 24, days: [["Lundi 21 septembre", 8]] }] },
    { name: "D", weeks: [{ no: 40, days: [["Mardi 29 septembre", 8]] }] }, // only 3 days in September
    { name: "E", weeks: [{ no: 39, contract: "Extra", volume: 39, days: [["Lundi 21 septembre", 8]] }] },
  ] });

  const rows = JourAbs.processWorkbook(wb).report;

  assert.deepEqual(
    rows.map((r) => [r.reason, r.contract, r.contractHours, r.net]),
    [
      ["no-hours", "CDI", 39, null],
      ["no-contract", "Aucun contrat", null, null],
      ["part-time", "CDI", 24, null],
      ["outside-month", "CDI", 39, null],
      ["ok", "Extra", 39, 4],
    ],
  );
});

test("normalizeName ignores case, accents and extra spaces", () => {
  assert.equal(JourAbs.normalizeName("  Zoé   MARTIN "), "zoe martin");
});

const week = (no, labels) => ({ no, days: labels.map(([label, hours]) => [label, hours]) });
const days = (list, hours = 8) => list.map((label) => [label, hours]);

test("extra days offset the absence days on the month total, not on the weeks", () => {
  // Week 41: 4.5 days (0.5 absent). Weeks 42 and 43: 5.5 days (0.5 extra each)
  const wb = octWorkbook([
    { name: "Eva GARNIER", weeks: [
      week(41, [...days(["Lundi 5 octobre", "Mardi 6 octobre", "Mercredi 7 octobre", "Jeudi 8 octobre"]), ["Vendredi 9 octobre", 4.5]]),
      week(42, [...days(["Lundi 12 octobre", "Mardi 13 octobre", "Mercredi 14 octobre", "Jeudi 15 octobre", "Vendredi 16 octobre"]), ["Samedi 17 octobre", 4]]),
      week(43, [...days(["Lundi 19 octobre", "Mardi 20 octobre", "Mercredi 21 octobre", "Jeudi 22 octobre", "Vendredi 23 octobre"]), ["Samedi 24 octobre", 4]]),
    ] },
  ]);

  const res = JourAbs.processWorkbook(wb);
  const ws = wb.getWorksheet("Fiche employés");

  assert.deepEqual(weekAbs(wb), [0.5, 0, 0]);
  assert.deepEqual([32, 33, 34].map((c) => ws.getCell(5, c).value.result ?? 0), [0, 0.5, -0.5]);
  assert.match(ws.getCell(5, 32).value.formula, /^MAX\(0,/);
  assert.match(ws.getCell(5, 33).value.formula, /^MAX\(0,/);
  const [row] = res.report;
  assert.deepEqual([row.jourAbs, row.joursEnPlus, row.net], [0, 0.5, -0.5]);
});

test("absence days larger than extra days keep the remainder as JOUR ABS", () => {
  // Week 41 empty (5 absent), week 42 with 5.5 days (0.5 extra)
  const wb = octWorkbook([
    { name: "Paul MARTIN", weeks: [
      { no: 41, days: [] },
      week(42, [...days(["Lundi 12 octobre", "Mardi 13 octobre", "Mercredi 14 octobre", "Jeudi 15 octobre", "Vendredi 16 octobre"]), ["Samedi 17 octobre", 4]]),
    ] },
  ]);

  const [row] = JourAbs.processWorkbook(wb).report;
  const ws = wb.getWorksheet("Fiche employés");

  assert.deepEqual([row.jourAbs, row.joursEnPlus, row.net], [4.5, 0, 4.5]);
  assert.deepEqual([32, 33, 34].map((c) => ws.getCell(5, c).value.result ?? 0), [4.5, 0, 4.5]);
});

test("a week-aligned export (28/09-01/11) belongs to October, not September", () => {
  const october = { first: Date.UTC(2026, 8, 28), last: Date.UTC(2026, 10, 1) };
  const november = { first: Date.UTC(2026, 10, 1), last: Date.UTC(2026, 10, 30) };
  const normalOctober = { first: Date.UTC(2026, 9, 1), last: Date.UTC(2026, 9, 31) };

  assert.equal(JourAbs.periodMonth(october), Date.UTC(2026, 9, 1));
  assert.equal(JourAbs.periodMonth(normalOctober), Date.UTC(2026, 9, 1));
  assert.equal(JourAbs.periodMonth(november), Date.UTC(2026, 10, 1));
  assert.equal(JourAbs.isPreviousMonth(october, november), true);
  assert.equal(JourAbs.isPreviousMonth(november, october), false);
});

test("a genuine September export is still two months before November", () => {
  const september = { first: Date.UTC(2026, 8, 1), last: Date.UTC(2026, 8, 30) };
  const november = { first: Date.UTC(2026, 10, 1), last: Date.UTC(2026, 10, 30) };

  assert.equal(JourAbs.isPreviousMonth(september, november), false);
});

test("the prime comes from the recap tab when it differs from the Fiche employés total", () => {
  // Fiche (raw export) says 250, the recap tab (final figure) says 350
  const wb = octWorkbook([{ name: "Paul MARTIN", prime: 250, weeks: [] }]);
  addSummaryTab(wb, [{ primeCol: 13, rows: [["MARTIN", "Paul", 350]] }]);

  assert.deepEqual(JourAbs.readSummary(wb).primes, [{ name: "Paul MARTIN", prime: 350 }]);
});

test("names are matched whatever their order, case and accents", () => {
  const wb = octWorkbook([
    { name: "Élodie Anne ROUX", prime: 0, weeks: [] },
    { name: "Jean Marc DUPONT", prime: 0, weeks: [] },
  ]);
  addSummaryTab(wb, [{ primeCol: 13, rows: [["ROUX", "Elodie Anne", 150], ["dupont", "JEAN marc", 250]] }]);

  assert.deepEqual(JourAbs.readSummary(wb).primes.map((p) => p.prime), [150, 250]);
});

test("each table of the recap tab has its own prime column", () => {
  const wb = octWorkbook([
    { name: "Paul MARTIN", prime: 0, weeks: [] },
    { name: "Eva GARNIER", prime: 0, weeks: [] },
  ]);
  addSummaryTab(wb, [
    { title: "CONTRATS STANDARDS", primeCol: 13, rows: [["MARTIN", "Paul", 350]] },
    { title: "FORFAITS JOUR", primeCol: 5, rows: [] },
    { title: "EXTRAS", primeCol: 7, rows: [["GARNIER", "Eva", 800]] },
  ]);

  assert.deepEqual(JourAbs.readSummary(wb).primes.map((p) => p.prime), [350, 800]);
});

test("an empty prime cell in the recap tab is 0, not the Fiche value", () => {
  const wb = octWorkbook([{ name: "Lina NOIR", prime: 350, weeks: [] }]);
  addSummaryTab(wb, [{ primeCol: 13, rows: [["NOIR", "Lina", undefined]] }]);

  assert.equal(JourAbs.readSummary(wb).primes[0].prime, 0);
});

test("an unreadable prime in the recap tab is reported as unreadable", () => {
  const wb = octWorkbook([{ name: "Paul MARTIN", prime: 100, weeks: [] }]);
  addSummaryTab(wb, [{ primeCol: 13, rows: [["MARTIN", "Paul", "à voir"]] }]);

  assert.equal(JourAbs.readSummary(wb).primes[0].prime, null);
});

test("employees missing from the recap tab, or a missing recap tab, keep the Fiche prime", () => {
  const withTab = octWorkbook([{ name: "Paul MARTIN", prime: 100, weeks: [] }, { name: "Lea BERNARD", prime: 200, weeks: [] }]);
  addSummaryTab(withTab, [{ primeCol: 13, rows: [["MARTIN", "Paul", 120]] }]);
  const withoutTab = octWorkbook([{ name: "Paul MARTIN", prime: 100, weeks: [] }]);

  assert.deepEqual(JourAbs.readSummary(withTab).primes.map((p) => p.prime), [120, 200]);
  assert.deepEqual(JourAbs.readSummary(withoutTab).primes.map((p) => p.prime), [100]);
});

test("processWorkbook reports the same recap-tab primes", () => {
  const wb = octWorkbook([{ name: "Paul MARTIN", prime: 250, weeks: [] }]);
  addSummaryTab(wb, [{ primeCol: 15, rows: [["MARTIN", "Paul", 350]] }]);

  assert.deepEqual(JourAbs.processWorkbook(wb).primes, [{ name: "Paul MARTIN", prime: 350 }]);
});

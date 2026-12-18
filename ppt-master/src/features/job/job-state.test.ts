import { describe, expect, test } from "vitest"

import type { JobEvent } from "@/lib/types"

import { DECK_STAGES, failWith, INSTALL_STAGES, reduce, startView } from "./job-state"

const event = (partial: Partial<JobEvent>): JobEvent => ({
  job: "install",
  kind: "log",
  stage: "",
  message: "",
  percent: null,
  ...partial,
})

const run = (events: Partial<JobEvent>[]) => events.reduce((view, e) => reduce(view, event(e)), startView(INSTALL_STAGES))

const statuses = (view: ReturnType<typeof startView>) => view.stages.map((s) => s.status)

describe("startView", () => {
  test("is running with every step waiting", () => {
    const view = startView(INSTALL_STAGES)

    expect(view.running).toBe(true)
    expect(statuses(view)).toEqual(["pending", "pending", "pending", "pending", "pending"])
  })
})

describe("reduce", () => {
  test("follows a step from start to finish", () => {
    const view = run([
      { kind: "stage", stage: "uv", message: "Téléchargement de uv" },
      { kind: "progress", stage: "uv", percent: 40 },
    ])
    expect(view.stages[0]).toMatchObject({ status: "running", percent: 40 })
    expect(view.detail).toBe("")

    const done = reduce(view, event({ kind: "stageDone", stage: "uv" }))
    expect(done.stages[0]).toMatchObject({ status: "done", percent: 100 })
  })

  test("a program's output line becomes the current detail and is kept in the log", () => {
    const view = run([{ kind: "stage", stage: "python", message: "Installation" }, { kind: "log", stage: "python", message: "Using CPython 3.12" }])

    expect(view.detail).toBe("Using CPython 3.12")
    expect(view.log).toEqual(["Using CPython 3.12"])
  })

  test("keeps only the most recent log lines", () => {
    const lines = Array.from({ length: 400 }, (_, i) => ({ kind: "log" as const, message: `line ${i}` }))

    const view = run(lines)

    expect(view.log).toHaveLength(300)
    expect(view.log[299]).toBe("line 399")
  })

  test("finishes the job on the done event", () => {
    const view = run([{ kind: "done", message: "PPT Master est prêt." }])

    expect(view).toMatchObject({ running: false, done: true, message: "PPT Master est prêt.", error: null })
  })

  test("marks the failing step and stores the message", () => {
    const view = run([
      { kind: "stageDone", stage: "uv" },
      { kind: "failed", stage: "skill", message: "Connexion impossible" },
    ])

    expect(statuses(view).slice(0, 3)).toEqual(["done", "failed", "pending"])
    expect(view).toMatchObject({ running: false, error: "Connexion impossible", cancelled: false })
  })

  test("blames the running step when the failure names none", () => {
    const view = run([{ kind: "stage", stage: "python", message: "x" }, { kind: "failed", message: "Échec (code 1)" }])

    expect(view.stages[2].status).toBe("failed")
  })

  test("recognises a cancellation", () => {
    const view = run([{ kind: "stage", stage: "uv", message: "x" }, { kind: "failed", stage: "uv", message: "Annulé" }])

    expect(view.cancelled).toBe(true)
  })

  test("ignores events for steps it does not know and never changes the previous view", () => {
    const before = startView(INSTALL_STAGES)

    const after = reduce(before, event({ kind: "progress", stage: "nope", percent: 50 }))

    expect(statuses(after)).toEqual(statuses(before))
    expect(before.running).toBe(true)
    expect(reduce(before, event({ kind: "stage", stage: "uv", message: "x" }))).not.toBe(before)
    expect(statuses(before)[0]).toBe("pending")
  })
})

describe("failWith", () => {
  test("shows an error that came only from the command result", () => {
    const view = failWith(startView(INSTALL_STAGES), "Erreur interne")

    expect(view).toMatchObject({ running: false, error: "Erreur interne" })
  })

  test("keeps the more precise error already received", () => {
    const view = run([{ kind: "failed", stage: "uv", message: "Connexion impossible" }])

    expect(failWith(view, "Erreur interne").error).toBe("Connexion impossible")
  })
})

describe("the deck job", () => {
  const deckEvents = (events: Partial<JobEvent>[]) =>
    events.reduce((view, e) => reduce(view, event({ job: "deck", ...e })), startView(DECK_STAGES))

  test("follows the three steps and keeps the running cost", () => {
    const view = deckEvents([
      { kind: "stage", stage: "prepare", message: "Préparation" },
      { kind: "stageDone", stage: "prepare" },
      { kind: "stage", stage: "design", message: "Claude crée la présentation" },
      { kind: "log", stage: "design", message: "Page écrite : 01.svg" },
      { kind: "usage", message: "≈ 0,40 $ · 20 k tokens" },
    ])

    expect(statuses(view)).toEqual(["done", "running", "pending"])
    expect(view.detail).toBe("Page écrite : 01.svg")
    expect(view.usage).toBe("≈ 0,40 $ · 20 k tokens")
  })

  test("the cost stays visible after the deck is done", () => {
    const view = deckEvents([{ kind: "usage", message: "≈ 2,00 $ · 100 k tokens" }, { kind: "done", message: "Bilan.pptx" }])

    expect(view.done).toBe(true)
    expect(view.usage).toBe("≈ 2,00 $ · 100 k tokens")
  })

  test("a failure keeps the cost and marks the running step", () => {
    const view = deckEvents([
      { kind: "stage", stage: "design", message: "x" },
      { kind: "usage", message: "≈ 1,00 $ · 50 k tokens" },
      { kind: "failed", message: "Le plafond de coût a été atteint" },
    ])

    expect(view.error).toContain("plafond")
    expect(view.usage).toBe("≈ 1,00 $ · 50 k tokens")
    expect(view.stages[1].status).toBe("failed")
  })
})

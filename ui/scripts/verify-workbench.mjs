import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import {
  chmod,
  mkdir,
  mkdtemp,
  readFile,
  readdir,
  writeFile,
} from "node:fs/promises";
import { resolve, join } from "node:path";
import { chromium } from "playwright";

const binary = resolve(
  process.argv[2] ?? "../sender-catalog-target/debug/mailroom",
);
const artifacts = resolve(process.argv[3] ?? ".audit/workbench-browser");
await mkdir(artifacts, { recursive: true, mode: 0o700 });
const home = await mkdtemp(join(artifacts, "home-"));
await chmod(home, 0o700);
const temp = join(home, "tmp");
await mkdir(temp, { mode: 0o700 });
const origin = "http://127.0.0.1:4173";
assert.equal(
  await fetch(`${origin}/api/session`).then(
    () => true,
    () => false,
  ),
  false,
  "Port 4173 must be free; never replace an owner server",
);
const checks = [],
  errors = [],
  violations = [];
function check(name) {
  checks.push(name);
  console.log(`ok ${name}`);
}
const browser = await chromium.launch({
  headless: true,
  env: { HOME: process.env.HOME, PATH: "/usr/bin:/bin:/usr/sbin:/sbin" },
});
let server;
async function start(mode) {
  let output = "";
  const child = spawn(binary, [mode], {
    env: {
      HOME: home,
      TMPDIR: temp,
      PATH: "/usr/bin:/bin",
      ...(process.env.MAILROOM_DISABLE_NATIVE_PICKER
        ? {
            MAILROOM_DISABLE_NATIVE_PICKER:
              process.env.MAILROOM_DISABLE_NATIVE_PICKER,
          }
        : {}),
    },
    stdio: ["ignore", "pipe", "pipe"],
  });
  child.stdout.on("data", (bytes) => {
    output += bytes;
  });
  child.stderr.on("data", (bytes) => {
    output += bytes;
  });
  const exited = once(child, "exit");
  for (let attempt = 0; attempt < 150; attempt++) {
    if (child.exitCode !== null)
      throw Error(`Test server exited ${child.exitCode}: ${output}`);
    if (
      await fetch(`${origin}/api/session`).then(
        (r) => r.ok,
        () => false,
      )
    )
      return { child, exited };
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  child.kill();
  throw Error("Test server did not start");
}
async function stop() {
  if (server) {
    server.child.kill("SIGTERM");
    await server.exited;
    server = undefined;
  }
}
const page = await browser.newPage({ viewport: { width: 1440, height: 1000 } });
page.on("pageerror", (error) => errors.push(error.message));
await page.addInitScript(() => {
  document.addEventListener("securitypolicyviolation", (event) => {
    window.__cspViolations ??= [];
    window.__cspViolations.push(event.violatedDirective);
  });
});
async function goto() {
  await page.goto(origin);
  await page.locator("h1").waitFor();
}
async function language(value) {
  await page.getByRole("combobox", { name: /Language|Sprache/ }).click();
  await page.getByRole("option", { name: value, exact: true }).click();
}
async function navigate(name) {
  if (
    await page
      .getByRole("button", { name: "Open navigation", exact: true })
      .isVisible()
  )
    await page
      .getByRole("button", { name: "Open navigation", exact: true })
      .click();
  await page
    .locator(".sidebar")
    .getByRole("button", { name, exact: true })
    .click();
}
async function noOverflow(label) {
  const info = await page.evaluate(() => {
    const scrollW = document.documentElement.scrollWidth;
    const innerW = innerWidth;
    if (scrollW <= innerW + 1) return { ok: true };
    let worst = null;
    for (const el of document.querySelectorAll("body *")) {
      const r = el.getBoundingClientRect();
      if (r.width === 0 || r.height === 0) continue;
      if (r.right > innerW + 1 || r.left < -1) {
        if (!worst || r.right > worst.right) {
          worst = {
            tag: el.tagName,
            cls: el.className,
            left: Math.round(r.left),
            right: Math.round(r.right),
            width: Math.round(r.width),
          };
        }
      }
    }
    return { ok: false, scrollW, innerW, worst };
  });
  assert.ok(
    info.ok,
    `${label} has no page-wide overflow (scrollWidth=${info.scrollW}, innerWidth=${info.innerW}, worst=${JSON.stringify(info.worst)})`,
  );
}
async function api(path, body) {
  return page.evaluate(
    async ({ path, body }) => {
      const { token } = await (await fetch("/api/session")).json();
      const response = await fetch(`/api/accounts/${path}`, {
        method: "POST",
        headers: {
          "content-type": "application/json",
          "x-mailroom-token": token,
        },
        body: JSON.stringify(body),
      });
      return { status: response.status, value: await response.json() };
    },
    { path, body },
  );
}
async function findExchanges(directory) {
  const found = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const path = join(directory, entry.name);
    if (entry.name === "exchange") found.push(path);
    else found.push(...(await findExchanges(path)));
  }
  return found;
}
function mcp(command, folder, input) {
  const result = spawnSync(binary, ["agent", command, "--folder", folder], {
    env: { HOME: home, PATH: "/usr/bin:/bin" },
    input: input ? JSON.stringify(input) : undefined,
    encoding: "utf8",
    timeout: 15000,
  });
  assert.equal(result.status, 0, `MCP ${command} succeeded`);
  const value = JSON.parse(result.stdout);
  assert.equal(value.isError, false);
  return JSON.parse(value.content[0].text);
}
try {
  server = await start("--local-vault");
  await goto();
  await page
    .getByRole("heading", { name: "Welcome to Mailroom", exact: true })
    .waitFor();
  const master = "invented browser vault password 902a";
  await page.getByLabel("Master password", { exact: true }).fill(master);
  await page
    .getByLabel("Repeat master password", { exact: true })
    .fill(master + "x");
  await page.getByRole("checkbox").check();
  await page.getByRole("button", { name: "Create vault", exact: true }).click();
  await page
    .getByRole("alert")
    .getByText("The passwords do not match.")
    .waitFor();
  await page.getByLabel("Master password", { exact: true }).fill(master);
  await page.getByLabel("Repeat master password", { exact: true }).fill(master);
  await page.getByRole("button", { name: "Create vault", exact: true }).click();
  await page
    .getByRole("button", { name: "Connect and scan", exact: true })
    .waitFor();
  // Verify 0-account Settings & Recovery Restore are reachable (UX Council P0 fix)
  await page
    .getByRole("button", { name: "Restore recovery bundle", exact: true })
    .click();
  await page
    .getByRole("heading", {
      name: "Encrypted recovery backup & restore",
      exact: true,
    })
    .waitFor();
  await page
    .getByRole("heading", { name: "T3 assistant settings", exact: true })
    .waitFor();
  await navigate("Overview");
  await page
    .getByRole("button", { name: "Connect and scan", exact: true })
    .waitFor();
  assert.ok(!(await page.content()).includes(master));
  check(
    "browser creates an encrypted vault, reaches 0-account Settings/Recovery, associates mismatch feedback, and clears credentials",
  );
  await stop();
  server = await start("--local-vault");
  await page.reload();
  await page
    .getByRole("heading", { name: "Welcome back", exact: true })
    .waitFor();
  await page
    .getByLabel("Master password", { exact: true })
    .fill("invented wrong browser password");
  await page
    .getByRole("button", { name: "Unlock Mailroom", exact: true })
    .click();
  await page
    .getByText("That master password did not open the vault. Try again.", {
      exact: true,
    })
    .waitFor();
  assert.equal(
    await page.getByLabel("Master password", { exact: true }).inputValue(),
    "",
  );
  await page.route("**/api/accounts/list", (route) =>
    route.fulfill({
      json: [
        {
          id: "returning-synthetic",
          provider: "mailbox_org",
          login: "returning@example.test",
          connection: "observed",
        },
      ],
    }),
  );
  await page.getByLabel("Master password", { exact: true }).fill(master);
  await page
    .getByRole("button", { name: "Unlock Mailroom", exact: true })
    .click();
  await page
    .getByRole("combobox", { name: "Select account", exact: true })
    .getByText("returning@example.test · mailbox.org", { exact: true })
    .waitFor();
  assert.equal(
    await page
      .getByRole("button", { name: "Connect and scan", exact: true })
      .count(),
    0,
  );
  await page.unrouteAll({ behavior: "wait" });
  // Verify top bar Lock button locks the vault and returns to Welcome back
  await page.getByRole("button", { name: "Lock vault", exact: true }).click();
  await page
    .getByRole("heading", { name: "Welcome back", exact: true })
    .waitFor();
  await page.getByLabel("Master password", { exact: true }).fill(master);
  await page
    .getByRole("button", { name: "Unlock Mailroom", exact: true })
    .click();
  await page
    .getByRole("button", { name: "Connect and scan", exact: true })
    .waitFor();
  const storage = await page.evaluate(() =>
    JSON.stringify({
      local: { ...localStorage },
      session: { ...sessionStorage },
    }),
  );
  assert.ok(!storage.includes(master) && !storage.includes("wrong browser"));
  check(
    "restart unlock loads saved-account listing, top-bar lock/unlock works, and wrong-password recovery leaves no password in storage",
  );
  // Verify /advanced.html is retired
  const advStatus = await fetch(`${origin}/advanced.html`).then((r) => r.status);
  assert.equal(advStatus, 404, "/advanced.html must be retired");
  check("/advanced.html is retired (404)");
  await stop();
  server = await start("--synthetic-accounts");
  await page.reload();
  await page
    .getByRole("button", { name: "Use demo account", exact: true })
    .click();
  await page
    .getByText("Scan complete", { exact: true })
    .filter({ visible: true })
    .first()
    .waitFor({ timeout: 60000 });
  await page
    .getByRole("heading", { name: "Mailbox activity", exact: true })
    .waitFor();
  assert.equal(
    await page.locator(".stats .stat").first().locator("strong").textContent(),
    "100",
  );
  check(
    "connect automatically starts the census and opens readable findings without report generation",
  );
  await page.setViewportSize({ width: 667, height: 375 });
  await page
    .getByRole("button", { name: "Open navigation", exact: true })
    .click();
  const shortSettings = page
    .locator(".mobile-drawer")
    .getByRole("button", { name: "Settings", exact: true });
  await shortSettings.scrollIntoViewIfNeeded();
  const settingsBox = await shortSettings.boundingBox();
  assert.ok(
    settingsBox &&
      settingsBox.y >= 0 &&
      settingsBox.y + settingsBox.height <= 375,
    "Settings remains reachable in a short landscape drawer",
  );
  await shortSettings.click();
  await page.getByRole("heading", { name: "Settings", exact: true }).waitFor();
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.locator("aside.sidebar").waitFor();
  const laptopSettings = page
    .locator("aside.sidebar")
    .getByRole("button", { name: "Settings", exact: true });
  await laptopSettings.scrollIntoViewIfNeeded();
  const laptopBox = await laptopSettings.boundingBox();
  assert.ok(
    laptopBox && laptopBox.y >= 0 && laptopBox.y + laptopBox.height <= 720,
    "Settings remains reachable on 1280x720 laptop desktop sidebar",
  );
  await page.setViewportSize({ width: 1440, height: 1000 });
  await navigate("Overview");
  check("short landscape drawer and 1280x720 desktop sidebar scroll cleanly to Settings");
  await page.screenshot({
    path: join(artifacts, "overview-desktop.png"),
    fullPage: true,
  });
  await navigate("Senders");
  await page
    .getByRole("textbox", { name: "Search senders", exact: true })
    .fill("does-not-exist");
  await page
    .getByRole("heading", { name: "No matching senders", exact: true })
    .waitFor();
  await navigate("Overview");
  await navigate("Senders");
  assert.equal(
    await page
      .getByRole("textbox", { name: "Search senders", exact: true })
      .inputValue(),
    "does-not-exist",
  );
  await page
    .getByRole("textbox", { name: "Search senders", exact: true })
    .fill("");
  check("task navigation preserves sender search state");
  const reportResponse = await api("report", {
    account: (await api("list", {})).value[0].id,
    as_of: Math.floor(Date.now() / 1000),
  });
  assert.equal(reportResponse.status, 200);
  const fixture = structuredClone(reportResponse.value),
    template = fixture.senders[0];
  fixture.senders = Array.from({ length: 1000 }, (_, i) => ({
    ...template,
    sender: `sender-${String(i).padStart(4, "0")}@example.test`,
    domain: "example.test",
    class: i % 2 ? "bulk" : "platform",
    counts: { ...template.counts, messages: i + 1, seen: 0 },
  }));
  await page.route("**/api/accounts/report", (route) =>
    route.fulfill({ json: fixture }),
  );
  await page.reload();
  await page
    .getByRole("heading", { name: "Senders", exact: true })
    .first()
    .waitFor();
  await page
    .getByRole("textbox", { name: "Search senders", exact: true })
    .fill("sender-0999");
  await page
    .locator(".senders-table")
    .getByText("sender-0999@example.test", { exact: true })
    .waitFor();
  assert.equal(await page.locator(".senders-table tbody tr").count(), 1);
  await page
    .getByRole("textbox", { name: "Search senders", exact: true })
    .fill("");
  assert.equal(await page.locator(".senders-table tbody tr").count(), 20);
  await page
    .getByRole("combobox", { name: "Filter by type", exact: true })
    .click();
  await page.getByRole("option", { name: "Bulk mail", exact: true }).click();
  await page.getByRole("button", { name: "Next page", exact: true }).click();
  assert.ok((await page.locator(".pagination").textContent()).includes("21"));
  await page
    .locator(".senders-table tbody tr")
    .first()
    .getByRole("button")
    .click();
  await page.getByRole("dialog").waitFor();
  await page.keyboard.press("Escape");
  await page.getByRole("dialog").waitFor({ state: "hidden" });
  await page.waitForFunction(() =>
    document.activeElement?.matches(".senders-table button"),
  );
  assert.ok(
    await page
      .locator(".senders-table tbody tr")
      .first()
      .getByRole("button")
      .evaluate((node) => node === document.activeElement),
  );
  check(
    "1000 senders support search, filtering, pagination, and dialog focus recovery",
  );
  await page.unroute("**/api/accounts/report");
  await page.reload();
  await navigate("Rules & deploy");
  await page
    .getByRole("button", { name: "Create local rules", exact: true })
    .click();
  await page
    .getByRole("button", { name: "Check saved rules", exact: true })
    .waitFor();
  await page
    .getByRole("button", { name: "Check saved rules", exact: true })
    .click();
  await page
    .getByRole("heading", { name: "Simulation on saved mail", exact: true })
    .waitFor();
  await page.getByText("Edit exact rule documents", { exact: true }).click();
  const original = await page
    .getByLabel("Override YAML", { exact: true })
    .inputValue();
  await page
    .getByLabel("Override YAML", { exact: true })
    .fill(original + "\n# invented draft");
  await navigate("Overview");
  await navigate("Rules & deploy");
  assert.ok(
    (
      await page.getByLabel("Override YAML", { exact: true }).inputValue()
    ).includes("invented draft"),
  );
  const firstAccount = (await api("list", {})).value[0];
  const createSecond = await api("synthetic-gmail", {});
  assert.equal(createSecond.status, 200);
  await page.reload();
  await page
    .getByRole("combobox", { name: "Select account", exact: true })
    .click();
  await page.getByRole("option", { name: /Gmail/ }).click();
  await page
    .getByRole("combobox", { name: "Select account", exact: true })
    .click();
  await page
    .getByRole("option", {
      name: `${firstAccount.login} · mailbox.org`,
      exact: true,
    })
    .click();
  await page.getByText("Edit exact rule documents", { exact: true }).click();
  await page
    .getByLabel("Override YAML", { exact: true })
    .fill(original + "\n# account switch draft");
  await page
    .getByRole("combobox", { name: "Select account", exact: true })
    .click();
  await page.getByRole("option", { name: /Gmail/ }).click();
  await page
    .getByRole("combobox", { name: "Select account", exact: true })
    .click();
  await page
    .getByRole("option", {
      name: `${firstAccount.login} · mailbox.org`,
      exact: true,
    })
    .click();
  assert.ok(
    (
      await page.getByLabel("Override YAML", { exact: true }).inputValue()
    ).includes("account switch draft"),
  );
  assert.equal(
    await page
      .getByRole("button", { name: "Save local rules", exact: true })
      .first()
      .isEnabled(),
    true,
  );
  await page
    .getByRole("button", { name: "Discard draft", exact: true })
    .click();
  check(
    "local rule creation and simulation work, and navigation preserves unsaved drafts",
  );
  await page
    .getByRole("combobox", { name: "Select account", exact: true })
    .click();
  await page.getByRole("option", { name: /Gmail/ }).click();
  await navigate("Overview");
  await page.getByRole("button", { name: "Scan mailbox", exact: true }).first().click();
  await page
    .getByText("Scan complete", { exact: true })
    .filter({ visible: true })
    .first()
    .waitFor({ timeout: 60000 });
  const secondAccount = (await api("list", {})).value.find(
    (value) => value.provider === "gmail",
  );
  await page
    .getByRole("combobox", { name: "Select account", exact: true })
    .click();
  await page
    .getByRole("option", {
      name: `${firstAccount.login} · mailbox.org`,
      exact: true,
    })
    .click();
  let mockedDelivered = false;
  await page.route("**/api/accounts/events*", async (route) => {
    if (mockedDelivered) {
      await route.continue();
      return;
    }
    mockedDelivered = true;
    const response = await route.fetch({ url: `${origin}/api/accounts/events` });
    const payload = await response.json();
    payload.status.job = {
      operation: "connect",
      account: secondAccount,
      progress: { state: "failed", saved: 0, folders: 0 },
      error: "invented failure",
    };
    await route.fulfill({ json: payload });
  });
  await api("write-mode", { live_writes: false });
  await page
    .getByRole("button", { name: "Connection settings", exact: true })
    .click();
  assert.ok(
    (
      await page
        .getByRole("combobox", { name: "Select account", exact: true })
        .textContent()
    ).includes("Gmail"),
  );
  await page.unrouteAll({ behavior: "wait" });
  check(
    "failed additional-account recovery selects the failed account before opening connection settings",
  );
  await navigate("Senders");
  const visibleSenders = page.locator(".senders-table").filter({ visible: true });
  const senderCheckboxes = visibleSenders.locator(
    'tbody tr input[type="checkbox"]',
  );
  const pickedSenders = [
    (await visibleSenders.locator("tbody tr strong").nth(0).textContent())?.trim(),
    (await visibleSenders.locator("tbody tr strong").nth(1).textContent())?.trim(),
  ];
  await senderCheckboxes.nth(0).check();
  await senderCheckboxes.nth(1).check();
  assert.equal(await visibleSenders.locator("tbody tr.row-selected").count(), 2);
  await page.getByText("2 senders selected").first().waitFor();
  await page
    .getByRole("combobox", { name: "Sort senders", exact: true })
    .click();
  await page.getByRole("option", { name: "Name A–Z", exact: true }).click();
  await page
    .getByRole("combobox", { name: "Sort senders", exact: true })
    .click();
  await page.getByRole("option", { name: "Most messages", exact: true }).click();
  assert.equal(await visibleSenders.locator("tbody tr.row-selected").count(), 2);
  const remainingSelected = await visibleSenders
    .locator("tbody tr.row-selected strong")
    .allTextContents();
  assert.deepEqual(
    remainingSelected.map((s) => s.trim()),
    pickedSenders,
  );
  await page
    .getByRole("button", { name: "Ask for recommendations", exact: true })
    .click();
  await page
    .getByRole("heading", { name: "Recommendations", exact: true })
    .waitFor();
  await page.getByText(/2 senders selected from Senders/).first().waitFor();
  await page
    .getByRole("button", { name: "Clear focus", exact: true })
    .click();
  check(
    "senders bulk selection survives sorting, highlights rows, and scopes Recommendations",
  );
  await navigate("Recommendations");
  let launchRequests = 0;
  await page.route("**/api/accounts/assistant", async (route) => {
    const body = route.request().postDataJSON();
    if (body.command.action === "launch") {
      const response = await route.fetch({
        postData: JSON.stringify({
          account: body.account,
          command: { action: "status" },
        }),
      });
      await route.fulfill({ response });
      launchRequests++;
    } else await route.continue();
  });
  await page
    .getByRole("button", { name: "Get recommendations", exact: true })
    .click();
  await page
    .getByRole("dialog")
    .getByText("Review what T3 will receive", { exact: true })
    .waitFor();
  await page.locator(".summary-preview").waitFor();
  assert.equal(
    await page.getByRole("dialog").locator(".domain-options [data-checked]").count(),
    0,
  );
  const launchResponse = page.waitForResponse(
    (response) =>
      response.url().endsWith("/api/accounts/assistant") &&
      response.request().postDataJSON()?.command?.action === "launch",
  );
  await page
    .getByRole("button", { name: "Share and open T3", exact: true })
    .click();
  await launchResponse;
  await page.getByText("Prepared", { exact: true }).waitFor();
  assert.equal(launchRequests, 1);
  await page.unrouteAll({ behavior: "wait" });
  const exchanges = await findExchanges(temp);
  assert.equal(exchanges.length, 1);
  const reviewed = mcp("read", exchanges[0]);
  const proposal = {
    version: 1,
    summary_sha256: reviewed.summary_sha256,
    recommendations: [
      {
        title: "Review travel filing",
        reason: "Invented browser verification. <img src=x onerror=alert(1)>",
        suggested_change: "Place travel matches in the TravelReview folder.",
      },
    ],
    rule_edits: { patches: [{ id: "topic.travel", folder: "TravelReview" }] },
  };
  mcp("submit", exchanges[0], proposal);
  mcp("submit", exchanges[0], proposal);
  await page
    .getByText("Review travel filing", { exact: true })
    .waitFor({ timeout: 10000 });
  assert.equal(
    await page
      .getByRole("button", { name: "Review proposal", exact: true })
      .count(),
    1,
  );
  await page.reload();
  await page
    .getByRole("button", { name: "Review proposal", exact: true })
    .click();
  await page
    .getByRole("dialog")
    .getByRole("button", { name: "Create local rules", exact: true })
    .click();
  await page
    .getByRole("heading", { name: "Effect on saved mail", exact: true })
    .waitFor();
  assert.equal(await page.locator(".recommendation-list img").count(), 0);
  await page
    .getByRole("button", { name: "Save local rules", exact: true })
    .click();
  await page
    .getByText(
      "Local rules saved. Open Rules & deploy to inspect simulation or deploy.",
      { exact: true },
    )
    .waitFor();
  await navigate("Rules & deploy");
  await page.getByText("Edit exact rule documents", { exact: true }).click();
  assert.ok(
    (
      await page.getByLabel("Override YAML", { exact: true }).inputValue()
    ).includes("TravelReview"),
  );
  // Gmail hides Sieve deploy tab; switch to mailbox.org to verify all 4 Base UI sub-tabs + arrow-key nav
  assert.equal(
    await page.getByRole("tab", { name: "Sieve deploy", exact: true }).count(),
    0,
    "Gmail must not show Sieve deploy tab",
  );
  await page
    .getByRole("combobox", { name: "Select account", exact: true })
    .click();
  await page
    .getByRole("option", {
      name: `${firstAccount.login} · mailbox.org`,
      exact: true,
    })
    .click();
  for (const sub of ["Folders", "Sieve deploy", "Placement check", "Local rules & proof"]) {
    await page.getByRole("tab", { name: sub, exact: true }).click();
  }
  await page.getByRole("tab", { name: "Local rules & proof", exact: true }).focus();
  await page.keyboard.press("ArrowRight");
  await page.waitForFunction(
    () => document.activeElement?.textContent?.includes("Folders"),
  );
  // Switch back to Gmail account where the saved proposal lives
  await page
    .getByRole("combobox", { name: "Select account", exact: true })
    .click();
  await page.getByRole("option", { name: /Gmail/ }).click();
  check(
    "browser shares masked summary, real MCP read/submit arrives automatically, Gmail hides Sieve deploy, and Base UI sub-tabs support arrow-key navigation",
  );
  // Exercise unified Organize views (Backlog, Invoices, Subscriptions, Addresses & wind-down, Activity & undo)
  await navigate("Backlog");
  await page.getByRole("heading", { name: "Backlog", exact: true }).waitFor();
  await navigate("Invoices");
  await page.getByRole("heading", { name: "Invoices", exact: true }).waitFor();
  await navigate("Subscriptions");
  await page.getByRole("heading", { name: "Subscriptions", exact: true }).waitFor();
  const reviewBar = page.getByRole("region", { name: "Batch subscription actions" });
  const firstList = page.locator("tbody").getByRole("checkbox").first();
  await firstList.waitFor();
  assert(!(await reviewBar.isVisible()), "no list is preselected");
  await firstList.click();
  await reviewBar.getByRole("combobox", { name: "Method for selected" }).click();
  await page.getByRole("option", { name: "Keep as is", exact: true }).click();
  await reviewBar.getByRole("button", { name: "Apply method" }).click();
  // The first confirmation answers as if something changed since the review.
  let changed = null;
  await page.route("**/api/accounts/subscription-review", async (route) => {
    const { command } = route.request().postDataJSON();
    if (command.action === "preview") {
      const response = await route.fetch();
      changed = await response.json();
      return route.fulfill({ response });
    }
    if (command.action !== "confirm" || !changed) return route.fallback();
    const json = { review: changed, set_aside: [] };
    changed = null;
    return route.fulfill({ json });
  });
  await reviewBar.getByRole("button", { name: "Preview selected actions" }).click();
  const review = page.getByRole("dialog", { name: "Review exact subscription actions" });
  await review.getByText("Mailroom contacts no one and opens nothing.").waitFor();
  const approve = async () => {
    for (const box of await review.getByRole("checkbox").all()) await box.click();
    await review.getByRole("button", { name: "Confirm actions" }).click();
  };
  await approve();
  const warning = review.getByRole("group", { name: "Something changed since your review" });
  await warning.and(page.locator(":focus")).waitFor();
  await approve();
  await review.waitFor({ state: "hidden" });
  await page.unroute("**/api/accounts/subscription-review");
  await page.getByRole("heading", { name: "Subscription action history", exact: true }).waitFor();
  await page.getByRole("button", { name: "Clear Keep", exact: true }).click();
  await page.getByText("Keep cleared", { exact: false }).first().waitFor();
  await page.getByRole("button", { name: "Clear Keep", exact: true }).waitFor({ state: "detached" });
  check("a subscription review of made-up mail is previewed, shown again after a change, confirmed and listed in the history, and its Keep is cleared");
  await navigate("Addresses & wind-down");
  await page
    .getByRole("heading", { name: "Addresses & wind-down", exact: true })
    .waitFor();
  for (const sub of ["Gmail forwarding", "Account wind-down", "Address ledger"]) {
    await page.getByRole("tab", { name: sub, exact: true }).click();
  }
  await navigate("Activity & undo");
  await page
    .getByRole("heading", { name: "Activity & undo", exact: true })
    .waitFor();
  await page.getByText("Account health", { exact: true }).waitFor();
  await page.getByText("Recent actions & undo trail", { exact: true }).waitFor();
  check("unified Backlog, Invoices, Subscriptions, Addresses & wind-down, and Activity & undo views render cleanly");
  // Clean up one list at one address, first in Gmail and then in mailbox.org
  const visible = (locator) => locator.filter({ visible: true }).first();
  const shown = (text) =>
    visible(page.getByText(text, { exact: true })).waitFor();
  const press = (name) =>
    visible(page.getByRole("button", { name, exact: true })).click();
  await navigate("Subscriptions");
  await press("Clean up inbox: offers.shop.example at team@home.example.test");
  await visible(
    page.getByRole("heading", {
      name: "Clean up offers.shop.example at team@home.example.test",
      exact: true,
    }),
  ).waitFor();
  await shown("0 of 14 messages selected");
  // The invoice view already knows documents in six messages of this list
  await shown("Left out · 6 messages");
  await visible(
    page.getByRole("combobox", { name: "Read state", exact: true }),
  ).click();
  await page.getByRole("option", { name: "Read", exact: true }).click();
  await shown("0 of 4 messages selected");
  assert.ok(
    await visible(
      page.getByRole("button", { name: "Select page (0)", exact: true }),
    ).isDisabled(),
    "Starred messages are never selected together",
  );
  await visible(
    page.getByRole("combobox", { name: "Read state", exact: true }),
  ).click();
  await page.getByRole("option", { name: "Read and unread", exact: true }).click();
  await press("Select page (10)");
  await shown("10 of 14 messages selected");
  await page.screenshot({
    path: join(artifacts, "list-cleanup-desktop.png"),
    fullPage: true,
  });
  await press("Archive");
  await visible(
    page.getByRole("checkbox", {
      name: "I checked the messages: Archive 10 messages.",
      exact: true,
    }),
  ).check();
  await page.screenshot({
    path: join(artifacts, "list-cleanup-archive-preview.png"),
    fullPage: true,
  });
  await press("Archive 10 messages");
  await shown("Cleanup finished.");
  await shown("0 of 4 messages selected");
  await visible(page.getByText(/^Finished: .+\d:\d\d:\d\d/)).waitFor();
  // Reload the list after a message is selected, with every read state flipped
  const backlogRoute = "**/api/accounts/backlog";
  let before;
  await page.route(backlogRoute, async (route) => {
    if (route.request().postDataJSON().command.action !== "list")
      return route.fallback();
    const response = await route.fetch();
    const list = await response.json();
    before = structuredClone(list.messages);
    for (const m of list.messages) m.read = !m.read;
    await route.fulfill({ response, json: list });
  });
  await visible(page.locator(".list-cleanup tbody").getByRole("checkbox")).check();
  await shown("1 of 4 messages selected");
  await press("Undo");
  await shown("1 of 14 messages selected");
  await page.unroute(backlogRoute);
  // Hold the preview's answer until the cleanup is closed
  let release;
  const released = new Promise((resolve) => (release = resolve));
  await page.route(backlogRoute, async (route) => {
    if (route.request().postDataJSON().command.action !== "preview")
      return route.fallback();
    const response = await route.fetch();
    await released;
    await route.fulfill({ response });
  });
  const isPreview = (request) =>
    request.url().endsWith("/api/accounts/backlog") &&
    request.postDataJSON().command.action === "preview";
  const asked = page.waitForRequest(isPreview);
  const answered = page.waitForResponse((r) => isPreview(r.request()));
  await press("Archive");
  const [sent] = (await asked).postDataJSON().command.options.intent
    .clean_up_list.messages;
  await press("Show whole backlog");
  release();
  await (await answered).finished();
  await page.waitForTimeout(300);
  await page.unroute(backlogRoute);
  assert.equal(
    sent.read,
    before.find((m) => m.uid === sent.uid).read,
    "A reload keeps what the user saw when selecting",
  );
  assert.equal(
    await page
      .locator(".list-cleanup")
      .or(page.getByRole("checkbox", { name: /^I (checked|reviewed)/ }))
      .filter({ visible: true })
      .count(),
    0,
    "A late cleanup preview never reaches the ordinary Backlog",
  );
  // Mark as read in a mailbox that cannot rule out a later change
  const box = (name) =>
    visible(page.getByRole("checkbox", { name, exact: true }));
  const cleanupButton = (name) =>
    visible(page.getByRole("button", { name, exact: true }));
  await navigate("Subscriptions");
  await press("Clean up inbox: offers.shop.example at team@home.example.test");
  await shown("0 of 14 messages selected");
  await press("Select page (10)");
  await box("Also mark as read when archiving or filing").check();
  await press("Archive");
  const both = "Archive 10 messages and mark as read";
  await box(`I checked the messages: ${both}.`).check();
  assert.ok(
    await cleanupButton(both).isDisabled(),
    "A run without Undo for the read state needs its own confirmation",
  );
  await page.setViewportSize({ width: 390, height: 900 });
  await language("Deutsch");
  await shown("10 Nachrichten archivieren und als gelesen markieren");
  await noOverflow("German confirmation without Undo at 390");
  await page.screenshot({
    path: join(artifacts, "list-cleanup-read-mobile-de.png"),
    fullPage: true,
  });
  await language("English");
  await page.setViewportSize({ width: 1440, height: 1000 });
  await box("Mark as read, although this cannot be undone.").check();
  await press(both);
  await shown("Cleanup finished.");
  await shown("0 of 4 messages selected");
  await shown("The read state cannot be undone");
  assert.equal(
    await page
      .getByRole("button", { name: "Undo read state", exact: true })
      .count(),
    0,
  );
  await press("Undo filing");
  await shown("0 of 14 messages selected");
  // Gmail Trash is its own action with a known expiry
  await press("Select page (10)");
  await press("Move to Trash");
  await visible(page.getByText(/for good after 30 days/)).waitFor();
  await box("I checked the messages: Move 10 messages to Trash.").check();
  await press("Move 10 messages to Trash");
  await shown("Cleanup finished.");
  await shown("0 of 4 messages selected");
  await press("Undo");
  await shown("0 of 14 messages selected");
  await press("Show whole backlog");
  const chooseAccount = async (option) => {
    await page
      .getByRole("combobox", { name: "Select account", exact: true })
      .click();
    await page.getByRole("option", option).click();
  };
  await chooseAccount({
    name: `${firstAccount.login} · mailbox.org`,
    exact: true,
  });
  await navigate("Subscriptions");
  await press("Clean up inbox: offers.shop.example at alias@home.example.test");
  await shown("0 of 10 messages selected");
  await press("Select page (6)");
  await press("Move to Trash");
  await visible(
    page.getByRole("heading", { name: "Move 6 messages to Trash", exact: true }),
  ).waitFor();
  await page.setViewportSize({ width: 390, height: 900 });
  await language("Deutsch");
  await shown("6 Nachrichten in den Papierkorb verschieben");
  await noOverflow("German Trash preview at 390");
  await page.screenshot({
    path: join(artifacts, "list-cleanup-trash-mobile-de.png"),
    fullPage: true,
  });
  await language("English");
  await page.setViewportSize({ width: 1440, height: 1000 });
  const trashConfirmation = page.getByRole("checkbox", {
    name: "I checked the messages: Move 6 messages to Trash.",
    exact: true,
  });
  await visible(trashConfirmation).check();
  // Opening the same cleanup again starts without selection or confirmation
  await navigate("Subscriptions");
  await press("Clean up inbox: offers.shop.example at alias@home.example.test");
  await shown("0 of 10 messages selected");
  assert.equal(await trashConfirmation.filter({ visible: true }).count(), 0);
  await press("Select page (6)");
  await press("Move to Trash");
  await visible(trashConfirmation).waitFor();
  assert.equal(await visible(trashConfirmation).isChecked(), false);
  await visible(trashConfirmation).check();
  // Stop the run before its first batch, then carry it on
  let stopped = false;
  await page.route(backlogRoute, (route) => {
    const body = route.request().postDataJSON();
    if (stopped || body.command.action !== "advance") return route.fallback();
    stopped = true;
    body.command.action = "stop";
    return route.continue({ postData: JSON.stringify(body) });
  });
  await press("Move 6 messages to Trash");
  await shown("Run stopped. You can resume it below.");
  await page.unroute(backlogRoute);
  await press("Resume");
  await shown("Cleanup finished.");
  await shown("0 of 4 messages selected");
  await page.screenshot({
    path: join(artifacts, "list-cleanup-finished.png"),
    fullPage: true,
  });
  await press("Undo");
  await shown("0 of 10 messages selected");
  // Filing and read state are undone separately
  const readCount = async () =>
    (await visible(page.getByText(/^Marked as read: \d+$/)).textContent()).match(
      /\d+/,
    )[0];
  await press("Select page (6)");
  await box("Also mark as read when archiving or filing").check();
  await press("Archive");
  await box("I checked the messages: Archive 6 messages and mark as read.").check();
  await press("Archive 6 messages and mark as read");
  await shown("Cleanup finished.");
  const marked = await readCount();
  await page.screenshot({
    path: join(artifacts, "list-cleanup-separate-undo.png"),
    fullPage: true,
  });
  await press("Undo read state");
  await shown(`Unread again: ${marked}`);
  await shown("0 of 4 messages selected");
  await press("Undo filing");
  await shown("0 of 10 messages selected");
  // Mark as read alone leaves the messages in the inbox
  await press("Select page (6)");
  await press("Mark as read");
  const alone = `Mark ${marked} messages as read`;
  await box(`I checked the messages: ${alone}.`).check();
  await press(alone);
  await shown("Cleanup finished.");
  await shown("0 of 10 messages selected");
  // A provider run that shows both Undo choices and what the read Undo leaves
  const opened = await api("backlog", {
    account: firstAccount.id,
    command: { action: "open" },
  });
  const demo = opened.value.runs.find(
    (run) =>
      run.plan.options.intent.clean_up_list?.mark_read &&
      run.plan.options.intent.clean_up_list.placement.kind === "archive",
  );
  const providerRun = {
    id: demo.id,
    receipt: demo.id,
    plan: {
      filing: demo.plan,
      binding: {
        account: firstAccount.id,
        source: "s",
        authority: "a",
        workspace: "w",
        material: "m",
      },
      saved_proof: "s",
      execution_proof: "e",
    },
    status: "complete",
    stop_requested: false,
    batches: [],
    reverse: [],
    undo_receipt: null,
    read: { conditional: true },
  };
  let readState = {
    undo_possible: true,
    marked: 3,
    already_read: 0,
    unproven: 0,
    unapplied: 0,
    changed: 0,
    pending: 0,
    uncertain: 0,
    undoable: 3,
    undo: null,
  };
  let undoSent;
  let closable = [];
  let nothingToUndo = false;
  let deadline = { run: demo.id, completed_at: null, undo_until: null, undo_open: true };
  const providerRoute = "**/api/accounts/backlog/protocol";
  await page.route(providerRoute, (route) => {
    const { command } = route.request().postDataJSON();
    if (command.action === "undo") undoSent = command;
    return route.fulfill({
      json:
        command.action === "undo_preview"
          ? {
              run: demo.id,
              messages: nothingToUndo
                ? []
                : [{ sender: "news@shop.example", subject: "Offer", delivered: null }],
              skipped: { changed_later: 2 },
              receipt: "r",
            }
          : {
              installed: true,
              recovery_hold: false,
              journal: { runs: [providerRun] },
              undo_deadlines: [deadline],
              closable,
              read_state: {
                [demo.id]: undoSent
                  ? {
                      ...readState,
                      undo: {
                        restored: 1,
                        skipped: { changed_later: 2 },
                        pending: 0,
                        uncertain: 0,
                      },
                    }
                  : readState,
              },
              limitations: "",
            },
    });
  });
  await page.reload();
  await cleanupButton("Undo filing…").waitFor();
  // Nothing says whether the messages still are read
  nothingToUndo = true;
  await press("Undo read state…");
  await shown(
    "There is nothing to undo. The read state of all messages of this run stays as it is.",
  );
  await page.keyboard.press("Escape");
  nothingToUndo = false;
  await press("Undo read state…");
  const later =
    "It changed after the run, so its read state may be a later choice";
  await shown(`${later}: 2`);
  await box("Mark unchanged messages from this run as unread again.").check();
  await page.screenshot({ path: join(artifacts, "list-cleanup-undo-read.png") });
  await press("Start undo");
  await shown("Unread again: 1");
  await shown(`Skipped. ${later}: 2`);
  assert.equal(undoSent.part, "read_state");
  // A conflict keeps the filing Undo, but not beside an open read Undo or
  // after the deadline
  undoSent = undefined;
  providerRun.status = "conflict";
  const undo = { restored: 0, skipped: {}, pending: 0, uncertain: 0 };
  for (const [changes, open, offered] of [
    [{ undo: { ...undo, restored: 1, skipped: { undo_unproven: 2 } } }, true, 1],
    [{ undo: { ...undo, pending: 3 } }, true, 0],
    [{ undo: { ...undo, uncertain: 3 } }, true, 0],
    [{ undo: null }, false, 0],
  ]) {
    readState = { ...readState, ...changes };
    deadline = { ...deadline, undo_open: open };
    await page.reload();
    await cleanupButton("Reconcile").waitFor();
    assert.equal(await cleanupButton("Undo filing…").count(), offered);
  }
  // An Undo whose approval changed ends in a run that can only be closed
  readState = { ...readState, undo: { ...undo, restored: 1, pending: 2 } };
  closable = [demo.id];
  await page.reload();
  await cleanupButton("Close run…").waitFor();
  closable = [];
  providerRun.closed = { at: 1, receipt: demo.id };
  await page.reload();
  await shown("Not yet unread again: 2");
  for (const name of ["Close run…", "Resume undo…", "Reconcile"])
    assert.equal(await cleanupButton(name).count(), 0, name);
  delete providerRun.closed;
  // A run that only marks shows its deadline while Undo is possible, and
  // otherwise why it is not
  providerRun.status = "complete";
  const { intent } = demo.plan.options;
  const keep = { ...intent.clean_up_list, placement: { kind: "keep" } };
  providerRun.plan.filing = {
    ...demo.plan,
    options: { ...demo.plan.options, intent: { clean_up_list: keep } },
  };
  deadline = { ...deadline, undo_until: 1893456000, undo_open: true };
  const until = page.getByRole("cell", { name: /2030/ });
  const leaves =
    "Undo leaves it read, because it may have changed right after the run marked it";
  for (const undoable of [3, 0]) {
    readState = { ...readState, undoable, undo: null };
    await page.reload();
    await shown("Marked as read: 3");
    assert.equal(await until.count(), undoable ? 1 : 0);
    assert.equal(await cleanupButton("Undo read state…").count(), undoable ? 1 : 0);
    if (undoable) assert.equal(await page.getByText(leaves).count(), 0);
    else await shown(`${leaves}: 3`);
  }
  await page.unroute(providerRoute);
  await chooseAccount({ name: /Gmail/ });
  check(
    "Subscriptions opens Backlog for one list and address, which archives, trashes or marks as read only the selection and undoes filing and read state separately",
  );
  // Exercise Overview cross-account health strip (2 accounts connected)
  await navigate("Overview");
  await shown("All connected accounts");
  check("Overview shows cross-account health strip when multiple accounts are connected");
  // Exercise Dark Mode toggle + automated WCAG AA contrast audit in both Light and Dark modes
  async function auditThemeContrast(expectedTheme) {
    await page.waitForTimeout(250);
    const result = await page.evaluate((theme) => {
      function parseRgb(str) {
        const m = str && str.match(/rgba?\((\d+),\s*(\d+),\s*(\d+)(?:,\s*([0-9.]+))?\)/);
        if (!m) return null;
        return [Number(m[1]), Number(m[2]), Number(m[3]), m[4] === undefined ? 1 : Number(m[4])];
      }
      function lum([r, g, b]) {
        const s = [r, g, b].map((v) => {
          const c = v / 255;
          return c <= 0.03928 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
        });
        return 0.2126 * s[0] + 0.7152 * s[1] + 0.0722 * s[2];
      }
      function contrast(a, b) {
        const la = lum(a);
        const lb = lum(b);
        return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
      }
      function effectiveBg(el) {
        let cur = el;
        while (cur && cur !== document.documentElement) {
          const bg = parseRgb(getComputedStyle(cur).backgroundColor);
          if (bg && bg[3] > 0.2) return bg;
          cur = cur.parentElement;
        }
        return parseRgb(getComputedStyle(document.documentElement).backgroundColor) || [255, 255, 255, 1];
      }
      const actualTheme = document.documentElement.dataset.theme;
      const isVisible = (node) => {
        if (!node || node.closest("[hidden]")) return false;
        const rect = node.getBoundingClientRect();
        return rect.width > 0 && rect.height > 0;
      };
      const samples = [];
      for (const sel of [
        "h1",
        ".muted",
        ".nav-item.active",
        ".readonly-badge",
        ".workbench-footer",
        ".recommend-banner h2",
        ".recommend-banner p",
      ]) {
        const el = Array.from(document.querySelectorAll(sel)).find(isVisible);
        if (!el) continue;
        const fg = parseRgb(getComputedStyle(el).color);
        const bg = effectiveBg(el);
        if (fg && bg) samples.push({ sel, ratio: Number(contrast(fg, bg).toFixed(2)) });
      }
      const skip = document.querySelector(".skip-link");
      if (skip instanceof HTMLElement) {
        const prev = document.activeElement;
        skip.focus({ preventScroll: true });
        const fg = parseRgb(getComputedStyle(skip).color);
        const bg = effectiveBg(skip);
        if (fg && bg) {
          samples.push({
            sel: ".skip-link:focus",
            ratio: Number(contrast(fg, bg).toFixed(2)),
          });
        }
        skip.blur();
        if (prev instanceof HTMLElement) prev.focus({ preventScroll: true });
      }
      const borderSamples = [];
      for (const sel of [".select-trigger", "input"]) {
        const el = Array.from(document.querySelectorAll(sel)).find((node) => {
          const rect = node.getBoundingClientRect();
          return rect.width > 0 && rect.height > 0;
        });
        if (!el) continue;
        const border = parseRgb(getComputedStyle(el).borderTopColor);
        const bg = effectiveBg(el.parentElement || el);
        if (border && bg) {
          borderSamples.push({
            sel,
            ratio: Number(contrast(border, bg).toFixed(2)),
          });
        }
      }
      return { actualTheme, expectedTheme: theme, samples, borderSamples };
    }, expectedTheme);
    assert.equal(result.actualTheme, expectedTheme);
    for (const sample of result.samples) {
      assert.ok(
        sample.ratio >= 4.5,
        `WCAG AA contrast failed in ${expectedTheme} mode for ${sample.sel}: ${sample.ratio}:1`,
      );
    }
    for (const sample of result.borderSamples) {
      assert.ok(
        sample.ratio >= 3.0,
        `WCAG 1.4.11 non-text border contrast failed in ${expectedTheme} mode for ${sample.sel}: ${sample.ratio}:1`,
      );
    }
  }
  // Cycle Auto -> Light -> Dark
  await page.locator(".theme-toggle").click();
  await auditThemeContrast("light");
  await page.locator(".theme-toggle").click();
  await auditThemeContrast("dark");
  await page.screenshot({
    path: join(artifacts, "overview-dark.png"),
    fullPage: true,
  });
  // Return to Light mode for remaining checks
  await page.locator(".theme-toggle").click();
  await page.locator(".theme-toggle").click();
  await auditThemeContrast("light");
  check("Dark and Light modes pass WCAG 2.1 AA contrast checks (>= 4.5:1) across key text and chrome");
  // Exercise Settings: Safety Mode modal + countdown + timers, Recovery bundle upload, Takeout .mbox import, T3 config
  await navigate("Settings");
  const settingsRegion = page.getByRole("region", { name: "Settings" });
  await settingsRegion
    .getByRole("button", { name: "Enable live writes for this session", exact: true })
    .click();
  await page
    .getByRole("dialog")
    .getByRole("checkbox")
    .check();
  await page
    .getByRole("dialog")
    .getByRole("button", { name: "Enable live writes", exact: true })
    .click();
  await page.getByRole("dialog").waitFor({ state: "hidden" });
  await page.locator(".badge-countdown").waitFor();
  await settingsRegion
    .getByRole("button", { name: "Manage / return to read-only", exact: true })
    .waitFor();
  await settingsRegion
    .getByRole("button", { name: "Manage / return to read-only", exact: true })
    .click();
  await page
    .getByRole("dialog")
    .getByRole("button", { name: "Return to read-only", exact: true })
    .click();
  await page.getByRole("dialog").waitFor({ state: "hidden" });
  await settingsRegion
    .getByRole("button", { name: "Enable live writes for this session", exact: true })
    .waitFor();
  // Upload a recovery bundle file via the Settings dropzone file input
  const sampleBundleId = "a".repeat(64);
  const sampleBundlePath = join(temp, `${sampleBundleId}.bundle`);
  await writeFile(sampleBundlePath, "synthetic-encrypted-bundle-payload");
  await settingsRegion
    .locator('input[type="file"][accept=".bundle,.jwe"]')
    .setInputFiles(sampleBundlePath);
  await settingsRegion
    .getByText(new RegExp(`Imported recovery bundle ${sampleBundleId}\\.bundle`))
    .waitFor();
  const mboxPath = join(temp, "sample-takeout.mbox");
  await writeFile(
    mboxPath,
    [
      "From 1@xxx Sat Nov 21 00:00:00 +0000 2026",
      "X-Gmail-Labels: Inbox,Unread",
      "From: Bank <info@dkb.de>",
      "To: owner@example.test",
      "Subject: Statement",
      "Date: Sat, 21 Nov 2026 00:00:00 +0000",
      "",
      "PRIVATE-BODY-NEVER-STORED",
      "",
    ].join("\n"),
  );
  await settingsRegion
    .getByLabel("Local .mbox file path", { exact: true })
    .fill(mboxPath);
  await settingsRegion
    .getByRole("button", { name: "Import .mbox headers", exact: true })
    .click();
  await settingsRegion.getByText(/Last import: 1 imported/).waitFor();
  await settingsRegion.getByLabel("T3 provider", { exact: true }).fill("anthropic");
  await settingsRegion.getByLabel("T3 model", { exact: true }).fill("claude-opus");
  await settingsRegion
    .getByRole("button", { name: "Save T3 settings", exact: true })
    .click();
  await settingsRegion
    .getByText("T3 assistant configuration saved for all accounts.", { exact: true })
    .waitFor();
  await settingsRegion
    .getByRole("button", { name: "Reset & save defaults", exact: true })
    .click();
  await settingsRegion
    .getByText("T3 assistant configuration saved for all accounts.", { exact: true })
    .waitFor();
  check("Settings Safety Mode countdown, recovery bundle upload, Takeout .mbox import, and T3 config work end-to-end");
  // Exercise the subscription setup: gap in the list, sending test, return, alias provider
  const setupGap = page
    .getByRole("row")
    .filter({ hasText: "alias@home.example.test" })
    .getByText("Send unsubscribe email: Not set up", { exact: true });
  await navigate("Subscriptions");
  await setupGap.first().click();
  await page
    .getByRole("row")
    .filter({ hasText: "alias@home.example.test" })
    .getByRole("button", { name: /^Open setting: Send unsubscribe email/ })
    .first()
    .click();
  const aliasSetting = settingsRegion.getByRole("group", { name: "alias@home.example.test", exact: true });
  await aliasSetting.and(page.locator(":focus")).waitFor();
  await page.screenshot({ path: join(artifacts, "subscription-setup.png") });
  await aliasSetting.getByRole("button", { name: /^Send test message/ }).click();
  const testDialog = page.getByRole("dialog", { name: "Send test message" });
  await testDialog.getByText("From: alias@home.example.test").waitFor();
  await testDialog.getByRole("checkbox").click();
  await testDialog.getByRole("button", { name: "Send test message", exact: true }).click();
  await testDialog.waitFor({ state: "hidden" });
  await aliasSetting.getByRole("button", { name: "Check mailbox", exact: true }).click();
  await aliasSetting.getByText("Ready", { exact: true }).waitFor();
  const keyField = settingsRegion.getByLabel("SimpleLogin API key", { exact: true });
  await keyField.fill("invented-demo-key");
  await settingsRegion.getByRole("button", { name: "Connect SimpleLogin", exact: true }).click();
  await settingsRegion.getByRole("button", { name: "Check forwarding", exact: true }).click();
  await aliasSetting.getByRole("button", { name: "Back to subscriptions", exact: true }).click();
  await page.getByText(/Forwarding changed\. Mailroom noticed it on/).first().waitFor();
  await setupGap.first().waitFor({ state: "detached" });
  await page.getByRole("button", { name: /^Show alias: shop@alias\.example\.test/ }).first().click();
  const shownAlias = page.getByRole("group", { name: "shop@alias.example.test", exact: true });
  await shownAlias.getByRole("link", { name: /SimpleLogin/ }).waitFor();
  await shownAlias.getByRole("button", { name: "Back to subscriptions", exact: true }).click();
  await page.getByRole("heading", { name: "Subscriptions", exact: true }).waitFor();
  await navigate("Settings");
  await settingsRegion.getByRole("button", { name: "Disconnect SimpleLogin", exact: true }).click();
  await page
    .getByRole("dialog")
    .getByRole("button", { name: "Disconnect SimpleLogin", exact: true })
    .click();
  await keyField.waitFor();
  // The alias panel stayed mounted, so it must read the aliases again.
  await navigate("Addresses & wind-down");
  await page
    .getByRole("group", { name: "shop@alias.example.test", exact: true })
    .getByText(/^Current forwarding: unknown\./)
    .waitFor();
  check("a gap in Subscriptions leads to its setting, a sending test closes it, and alias forwarding changes are shown");
  // Automated DOM accessibility audit across all views (single h1, accessible names, landmarks, tablist ARIA)
  async function auditAccessibility(contextName) {
    const issues = await page.evaluate(() => {
      const problems = [];
      const visible = (el) => {
        if (!el || el.closest('[hidden], [aria-hidden="true"]')) return false;
        const st = getComputedStyle(el);
        return st.display !== "none" && st.visibility !== "hidden" && el.getBoundingClientRect().width > 0;
      };
      const h1s = [...document.querySelectorAll("h1")].filter(visible);
      if (h1s.length !== 1) problems.push(`expected 1 visible h1, found ${h1s.length}`);
      for (const btn of [...document.querySelectorAll("button")].filter(visible)) {
        const name = (btn.getAttribute("aria-label") || btn.textContent || "").trim();
        if (!name) problems.push(`unlabeled button: ${btn.outerHTML.slice(0, 80)}`);
      }
      for (const inp of [...document.querySelectorAll("input:not([type=hidden]):not([type=file]), textarea")].filter(visible)) {
        const labelled =
          Boolean(inp.getAttribute("aria-label")) ||
          Boolean(inp.getAttribute("aria-labelledby")) ||
          Boolean(inp.closest("label")) ||
          (inp.id && Boolean(document.querySelector(`label[for="${inp.id}"]`)));
        if (!labelled) problems.push(`unlabeled input: ${inp.outerHTML.slice(0, 80)}`);
      }
      for (const tab of [...document.querySelectorAll('[role="tab"]')].filter(visible)) {
        if (!tab.hasAttribute("aria-selected")) problems.push(`tab missing aria-selected`);
      }
      return problems;
    });
    assert.deepEqual(issues, [], `A11y issues on ${contextName}: ${issues.join("; ")}`);
  }
  for (const name of [
    "Overview",
    "Senders",
    "Recommendations",
    "Rules & deploy",
    "Backlog",
    "Invoices",
    "Subscriptions",
    "Addresses & wind-down",
    "Activity & undo",
    "Settings",
  ]) {
    await navigate(name);
    await auditAccessibility(name);
  }
  check("automated accessibility audit passes across all 10 workbench views");
  await page.setViewportSize({ width: 320, height: 900 });
  await page
    .getByRole("button", { name: "Open navigation", exact: true })
    .waitFor();
  await page.locator(".sidebar").waitFor({ state: "detached" });
  assert.equal(await page.locator(".sidebar").count(), 0);
  await page
    .getByRole("button", { name: "Open navigation", exact: true })
    .click();
  await page.waitForFunction(() =>
    document.activeElement?.closest(".mobile-drawer"),
  );
  await page.keyboard.press("Shift+Tab");
  await page.waitForFunction(
    () => document.activeElement?.closest(".mobile-drawer"),
    null,
    { timeout: 3000 },
  );
  assert.ok(
    await page.evaluate(
      () => document.activeElement?.closest(".mobile-drawer") !== null,
    ),
  );
  for (let step = 0; step < 14; step++) {
    await page.keyboard.press("Tab");
    await page.waitForFunction(
      () => document.activeElement?.closest(".mobile-drawer"),
      null,
      { timeout: 3000 },
    );
    assert.ok(
      await page.evaluate(
        () => document.activeElement?.closest(".mobile-drawer") !== null,
      ),
    );
  }
  await page.keyboard.press("Escape");
  await page.waitForFunction(
    () =>
      document.activeElement?.getAttribute("aria-label") === "Open navigation",
  );
  await page.locator(".sidebar").waitFor({ state: "detached" });
  assert.equal(await page.locator(".sidebar").count(), 0);
  await page
    .getByRole("button", { name: "Open navigation", exact: true })
    .click();
  await page
    .locator(".mobile-drawer")
    .getByRole("button", { name: "Senders", exact: true })
    .click();
  await page.waitForFunction(
    () =>
      document.activeElement?.tagName === "H1" &&
      document.activeElement?.textContent?.trim() === "Senders",
  );
  check(
    "mobile navigation has no hidden tab stops, traps focus while open, focuses H1 on navigate, and restores trigger on Esc",
  );
  for (const width of [320, 390, 768, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    for (const name of [
      "Overview",
      "Senders",
      "Recommendations",
      "Rules & deploy",
      "Backlog",
      "Invoices",
      "Subscriptions",
      "Addresses & wind-down",
      "Activity & undo",
      "Settings",
    ]) {
      await navigate(name);
      await noOverflow(`${name} at ${width}`);
      if (width === 390 && name === "Overview") {
        const badgeBox = await page.locator(".demo-badge").boundingBox();
        assert.ok(
          badgeBox && badgeBox.width > 0 && badgeBox.height > 0,
          "Synthetic demo badge stays visible at 390px",
        );
      }
    }
  }
  await page.setViewportSize({ width: 390, height: 900 });
  await page.locator(".theme-toggle").click();
  for (const name of ["Overview", "Senders", "Rules & deploy", "Subscriptions", "Settings"]) {
    await navigate(name);
    await noOverflow(`Dark ${name} at 390`);
  }
  await page.locator(".theme-toggle").click();
  await page.locator(".theme-toggle").click();
  await page.setViewportSize({ width: 320, height: 900 });
  await navigate("Overview");
  await language("Deutsch");
  await noOverflow("German overview at 320");
  await page.setViewportSize({ width: 390, height: 900 });
  await noOverflow("German overview at 390");
  await page.setViewportSize({ width: 320, height: 900 });
  await page.screenshot({
    path: join(artifacts, "overview-mobile-de.png"),
    fullPage: true,
  });
  await page
    .getByRole("button", { name: "Navigation öffnen", exact: true })
    .click();
  await page
    .locator(".sidebar")
    .getByRole("button", { name: "Vorschläge", exact: true })
    .click();
  await page
    .getByRole("button", {
      name: "Gespeicherten Vorschlag ansehen",
      exact: true,
    })
    .click();
  await noOverflow("German proposal at 320");
  await page.keyboard.press("Escape");
  check(
    "all core pages fit 320, 768, and 1440 pixels, including German proposal review",
  );
  assert.deepEqual(errors, []);
  violations.push(...(await page.evaluate(() => window.__cspViolations ?? [])));
  assert.deepEqual(violations, []);
  const denied = await api("backlog", {
    account: (await api("list", {})).value[0].id,
    command: { action: "execute" },
  });
  assert.notEqual(denied.status, 200);
  check(
    "no browser runtime or CSP errors and direct provider mutation remains refused",
  );
  await writeFile(
    join(artifacts, "results.json"),
    JSON.stringify(
      {
        checks,
        mountedBrowser: "passed",
        t3Launch: "intercepted; adapter covered by real dummy-CLI Rust tests",
        errors,
        violations,
      },
      null,
      2,
    ) + "\n",
  );
} catch (error) {
  await page
    .screenshot({ path: join(artifacts, "failure.png"), fullPage: true })
    .catch(() => {});
  await writeFile(
    join(artifacts, "failure-dom.txt"),
    await page.locator("body").innerText(),
  ).catch(() => {});
  throw error;
} finally {
  await browser.close();
  await stop();
}

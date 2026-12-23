import assert from "node:assert/strict";
import { join } from "node:path";

const route = "**/api/accounts/subscription-review";
const setupRoute = "**/api/accounts/subscription-setup";

/** Walks the Subscriptions page with the invented lists of the demo. */
export async function verifySubscriptions({ page, navigate, check, artifacts, api }) {
  const button = (name, scope = page) =>
    scope.getByRole("button", { name, exact: typeof name === "string" });
  const list = (name) =>
    page.locator(".sub-list").filter({
      has: page.getByRole("heading", { name, level: 3, exact: true }),
    });
  const group = (name) =>
    page.locator(".sub-group").filter({
      has: page.getByRole("heading", { name: new RegExp(`^${name} \\d+$`) }),
    });
  const bar = page.getByRole("region", { name: "Your choices", exact: true });
  const batch = page.locator(".sub-batch");
  const running = page.locator('.sub-batch[data-running="true"]');
  const review = page.locator(".sub-review");
  const focused = (locator) => locator.and(page.locator(":focus")).waitFor();
  const choose = (name) =>
    button(new RegExp(`^Choose for ${name}(,|$)`)).click();
  const pick = (name) => page.getByRole("radio", { name }).check();
  const box = (locator) => locator.evaluate((node) => node.getBoundingClientRect().toJSON());
  /** Changes the next answers of one command before the page sees them. */
  const answer = (action, change, path = route) =>
    page.route(path, async (intercepted) => {
      const { command, account } = intercepted.request().postDataJSON();
      if (command.action !== action) return intercepted.fallback();
      const response = await intercepted.fetch();
      return intercepted.fulfill({
        response,
        json: change(await response.json(), account),
      });
    });
  const reload = async () => {
    const opened = page.waitForResponse(
      (r) =>
        r.url().endsWith("subscription-review") &&
        r.request().postDataJSON().command.action === "open",
    );
    await button("Refresh").click();
    await opened;
  };
  /** The answer of the server itself, without the page. */
  const open = async () => {
    const as_of = Math.floor(Date.now() / 1000);
    const { status, value } = await api("subscription-review", {
      command: { action: "open", as_of },
    });
    assert.equal(status, 200);
    return value;
  };

  // An old scan proves no suggestion, so the page offers a new one first.
  let old = true;
  await answer("open", (view) => {
    if (old)
      for (const { report } of view.accounts)
        for (const row of report.rows)
          row.suggestion = {
            ...row.suggestion,
            state: "evidence_missing",
            reason: "scan_too_old",
          };
    return view;
  });
  // A scan that the page does not know about yet holds the lists back.
  let heldBack = 2;
  await page.route(route, (intercepted) =>
    intercepted.request().postDataJSON().command.action === "open" &&
    heldBack-- > 0
      ? intercepted.fulfill({
          status: 422,
          json: { error: "Wait for census completion", code: "job_running" },
        })
      : intercepted.fallback(),
  );
  await navigate("Subscriptions");
  await page.getByRole("heading", { name: "Subscriptions", exact: true }).waitFor();
  await page.getByText("Mailroom is still scanning. Your lists load afterwards.").waitFor();
  assert.equal(await page.getByText("Wait for census").count(), 0);
  await list("Garden news").waitFor();
  assert.ok(heldBack < 0, "the page asked again until the scan was over");
  check("Subscriptions waits for a running scan and then loads the lists without an error");
  assert.equal(await group("Worth reviewing").count(), 0);
  old = false;
  const scanned = page.waitForRequest("**/api/accounts/scan");
  await button("Scan now: owner@example.test").click();
  await scanned;
  await group("Worth reviewing").waitFor({ timeout: 30000 });
  assert.equal(await button(/^Scan now/).count(), 0);
  await page.unrouteAll({ behavior: "wait" });
  check("Subscriptions offers a scan when the last one is too old for a suggestion");

  // An account needs a sending test before Mailroom sends an email for it.
  const kitchenList = list("Kitchen club");
  await choose("Kitchen club");
  await pick(/^Stop it/);
  assert.equal(await page.getByRole("radio", { name: "Email" }).count(), 0);
  await kitchenList.getByText(/^Request by email.*: Not set up$/).waitFor();
  await kitchenList
    .getByRole("button", { name: /^Open setting: Request by email.*, Kitchen club$/ })
    .click();
  const sender = page.getByRole("group", { name: "team@home.example.test", exact: true });
  await focused(sender);
  await button(/^Send test message/, sender).click();
  const testDialog = page.getByRole("dialog", { name: "Send test message" });
  await testDialog.getByRole("checkbox").click();
  await button("Send test message", testDialog).click();
  await testDialog.waitFor({ state: "hidden" });
  await button("Check mailbox", sender).click();
  await sender.getByText("Ready", { exact: true }).waitFor();
  await button("Back to subscriptions", sender).click();
  await page.getByRole("radio", { name: "Email" }).waitFor();
  assert.equal(await kitchenList.getByText(/^Request by email.*: Not set up$/).count(), 0);
  await button(/^Close/, kitchenList).click();

  // A rule of an earlier version needs local rules in the account.
  const { documents } = await page.evaluate(async () => {
    const { token } = await (await fetch("/api/session")).json();
    const headers = { "x-mailroom-token": token };
    return (await fetch("/api/sample", { headers })).json();
  });
  for (const { account } of (await open()).accounts) {
    const { value } = await api("workspace/open", { account });
    const saved = await api("workspace/save", {
      account,
      revision: value.revision,
      input: {
        documents,
        pins: [],
        as_of: Math.floor(Date.now() / 1000),
        baseline: "current",
      },
    });
    assert.equal(saved.status, 200);
  }

  // An expired account is named once, and a filing rule says what it still needs.
  let expired = null;
  await answer(
    "open",
    (view, account) => {
      expired ??= account;
      if (account === expired) view.setup.needs.mailbox.state = "expired";
      view.setup.needs.filing.state = "not_set_up";
      for (const alias of view.setup.aliases)
        if (alias.sending) alias.sending.state = "no_vault";
      return view;
    },
    setupRoute,
  );
  await answer("open", (view) => {
    for (const { report, filing } of view.accounts) {
      filing.access = { mode: "user" };
      for (const row of report.rows) {
        row.needs_sender_proof ||= row.methods.includes("local_mail");
        row.methods = row.methods.filter((m) => m !== "local_mail");
      }
    }
    return view;
  });
  await reload();
  await page.getByText(/^Access to \S+@example\.test expired\./).waitFor();
  assert.equal(await page.getByText(/expired/).count(), 1);
  const gardenCard = list("Garden news");
  await choose("Garden news");
  await gardenCard.getByText(/^Request by email.*: Not available for this account$/).waitFor();
  assert.equal(
    await button(/^Open setting: Request by email/, gardenCard).count(),
    0,
    "a method that the account can never use has no link",
  );
  await pick(/^Decide for each account/);
  for (const file of await gardenCard.getByRole("radio", { name: "File it" }).all())
    await file.check();
  // Nobody can change filters in Gmail for the user, so no setting helps there.
  const gap = gardenCard.getByText("Filing rule: Not set up", { exact: true });
  await gap.waitFor();
  assert.equal(await gap.count(), 1);
  await button(
    "Open setting: Filing rule, Garden news, owner@example.test",
    gardenCard,
  ).waitFor();
  await button("Undo this choice", gardenCard).click();
  await button(/^Close/, gardenCard).click();
  await page.unrouteAll({ behavior: "wait" });
  await reload();
  await page.getByText(/^Access to/).waitFor({ state: "detached" });
  check("the card says what an account still needs, links to it when the user can fix it, and names an expired account once");

  // An alias forwards this list to both accounts. Until Mailroom can check that, there is
  // no shared request, and the card leads to the setting.
  const alias = "alias@home.example.test";
  const provider = page.locator('[data-setup-target="alias_provider"]').filter({ visible: true });
  await choose("Garden news");
  await gardenCard.getByText("No shared request for all accounts", { exact: true }).waitFor();
  await gardenCard.getByText(/^Mailroom cannot check which mailboxes alias@.* connect SimpleLogin/).waitFor();
  await button("Open setting: SimpleLogin, Garden news", gardenCard).click();
  await focused(provider);
  await provider.getByLabel("SimpleLogin API key", { exact: true }).fill("invented-demo-key");
  await button("Connect SimpleLogin", provider).click();
  await button("Back to subscriptions", provider).click();
  await gardenCard.getByText("No shared request for all accounts", { exact: true }).waitFor({ state: "detached" });
  const both = /(owner@example\.test and second@example\.test|second@example\.test and owner@example\.test)/.source;
  const reach = new RegExp(`^The sender knows only ${alias}, so one request stops the list in ${both} and for everyone who reads family@example\\.test\\.$`);
  await gardenCard.getByRole("radio", { name: /^Stop it The sender knows only/ }).waitFor();
  await gardenCard.getByText(reach).waitFor();
  // The link that the user opens ends the list for the same people.
  await pick(/^Stop it/);
  await pick(/^Get the link and do it myself/);
  await button("Check and approve", bar).click();
  await review.getByText(new RegExp(`you stop its mail to ${alias} yourself\\. That mail reaches ${both}\\. The link also covers everyone who reads family@example\\.test\\.$`)).waitFor();
  await review.getByText("Table and single actions").click();
  await review.locator("dl > div").filter({ hasText: "Counts for" }).getByText(/^[a-z]+@example\.test, [a-z]+@example\.test,? and family@example\.test$/).waitFor();
  await button("Back to Subscriptions", review).click();
  await button("Undo this choice", gardenCard).click();
  // Without a request, the card says why and still offers what works in each account.
  await answer("open", (view) => {
    for (const offer of view.shared)
      Object.assign(offer, { withheld: "delivery_unproven", methods: [] });
    for (const { report } of view.accounts)
      for (const row of report.rows.filter((r) => r.shared))
        Object.assign(row, {
          methods: ["mute", "keep"],
          request_withheld: "delivery_unproven",
          relay_link_only: true,
        });
    return view;
  });
  await reload();
  await gardenCard.getByText("No request for now", { exact: true }).waitFor();
  await gardenCard.getByText(/^Not every account has mail that proves this list comes through/).waitFor();
  await gardenCard.getByText(/^This mail names only a link of your alias service/).waitFor();
  assert.equal(await gardenCard.getByRole("radio", { name: /^Stop it/ }).count(), 0);
  await gardenCard.getByRole("radio", { name: /^Decide for each account/ }).waitFor();
  await page.unrouteAll({ behavior: "wait" });
  /** As if only `from` had mail of Garden news, and a check proved who gets it now. */
  const ownRequest = (view, from, reach) => {
    view.shared = view.shared.filter((o) => o.id !== offered.id);
    for (const { account, report } of view.accounts) {
      const asks = offered.accounts.find((a) => a.account === account)?.subscription;
      const row = report.rows.find((r) => r.id === asks);
      if (row) view.reaches[row.list_key] = reach;
      report.rows = report.rows.filter((r) => r.shared !== offered.id);
      if (row && account === from.account)
        report.rows.push({ ...row, list_name: "Garden news", shared: undefined, methods: ["one_click", "browser_preparation", "mute", "keep"] });
    }
  };
  const now = await open();
  const gardenRow = now.accounts.flatMap((a) => a.report.rows).find((r) => r.shared && r.list_name === "Garden news");
  const offered = now.shared.find((o) => o.id === gardenRow.shared);
  const members = offered.accounts.map(({ account, login }) => ({ account, login }));
  // A Keep in an account that the alias left behind holds nothing back, and it is named.
  const third = { account: "former", login: "third@example.test" };
  const lifts = /^You keep this list in (former|third@example\.test), but alias@home\.example\.test no longer forwards there\./;
  let mailLeft = false;
  let onlyIn = null;
  await answer("open", (view) => {
    const of = (row) => row.shared && row.list_name === "Garden news";
    const { report, ...first } = view.accounts.find((a) => a.report.rows.some(of));
    const row = report.rows.find(of);
    const at = row.last_arrival - 60;
    view.accounts.push({
      ...first,
      account: third.account,
      report: { ...report, rows: mailLeft ? [{ ...row, account: third.account, last_arrival: at }] : [] },
      mutes: {},
      history: [{
        id: "former-keep", subscription: row.id, sender_key: row.sender, method: "keep", time: at,
        status: "prepared", host: null, payload_digest: "", http_status: null, success: "unknown",
        claim: "kept", needs_attention: false, earlier: false, events: [{ at, source: "user" }],
        list_key: row.list_key, list_name: null, list: { recipient: alias, list_id: row.list_id },
      }],
    });
    if (onlyIn) ownRequest(view, onlyIn, { accounts: [onlyIn], other_mailboxes: [] });
    return view;
  });
  await answer("preview", (plan) => {
    for (const act of plan.previews.flatMap((p) => p.actions)) act.lifted_keeps = [third];
    return plan;
  });
  await reload();
  await button("Clear Keep for Garden news in former", gardenCard).waitFor();
  const stops = gardenCard.getByRole("radio", { name: /^Stop it/ });
  assert.ok(await stops.isEnabled(), "the Keep holds nothing back without its mail either");
  await gardenCard.getByText(lifts).waitFor();
  onlyIn = members[0];
  await reload();
  await gardenCard.getByRole("radio", { name: /^Stop it The sender knows only/ }).waitFor({ state: "detached" });
  assert.ok(await stops.isEnabled(), "nor without a shared request");
  await gardenCard.getByText(lifts).waitFor();
  onlyIn = null;
  mailLeft = true;
  await reload();
  await gardenCard.getByText(lifts).waitFor();
  await pick(/^Stop it/);
  await pick(/^One-click request/);
  await button("Check and approve", bar).click();
  await review.getByText(lifts).waitFor();
  await review.getByText(new RegExp(`stop its mail to ${alias}, which reaches ${both}\\. The request also covers everyone who reads family@example\\.test\\.$`)).waitFor();
  await review.getByText("Table and single actions").click();
  const covers = await review.locator(".sub-facts dd").allInnerTexts();
  assert.ok(covers.some((text) => new RegExp(`^${both}$`).test(text)), `${covers}`);
  assert.ok(!covers.some((text) => text.includes(third.login)), "the request leaves the former account out");
  await button("Back to Subscriptions", review).click();
  await button("Undo this choice", gardenCard).click();
  await page.unrouteAll({ behavior: "wait" });
  await reload();
  await button(/^Close/, gardenCard).click();
  await gardenCard.getByText(reach).waitFor();
  check("a shared list names its alias and everyone a request reaches, or says why there is no request and leads to the setting, and a Keep that the alias left behind is named before the approval");

  // The mail that names the request can be older than the last change of the forwarding.
  const [before, after] = members;
  const next = (login, scope) =>
    scope.getByRole("table", { name: "Where the next message goes" })
      .getByRole("row").filter({ has: page.getByRole("rowheader", { name: login, exact: true }) });
  for (const [accounts, says, counts] of [
    [[after], new RegExp(`stop its mail to ${alias}, which reaches ${after.login}\\.$`), after.login],
    [[], new RegExp(`stop its mail to ${alias}, which currently forwards to nobody\\.$`), "nobody"],
    // The check is too old, so only mail from before tells who got it.
    [null, new RegExp(`stop its mail to ${alias}, which has arrived in ${before.login} so far\\. Mailroom cannot check who gets it now\\.$`), null],
  ]) {
    const reaches = accounts ? { accounts, other_mailboxes: [] } : undefined;
    const stopped = accounts?.length ?? 0;
    await answer("open", (view) => (ownRequest(view, before, reaches), view));
    await page.route(route, async (intercepted) => {
      const sent = intercepted.request().postDataJSON();
      if (sent.command.action !== "preview") return intercepted.fallback();
      // The demo offers only the shared request, so its plan becomes the one of an account.
      const [selection] = sent.command.input.selections;
      assert.deepEqual([selection.account, selection.shared], [before.account, undefined]);
      selection.shared = true;
      const response = await intercepted.fetch({ postData: sent });
      const plan = await response.json();
      assert.equal(response.status(), 200, JSON.stringify(plan));
      plan.previews = plan.previews.filter((p) => p.actions.some((a) => a.account === before.account));
      for (const act of plan.previews.flatMap((p) => p.actions)) {
        delete act.shared;
        act.reaches = reaches;
      }
      return intercepted.fulfill({ response, json: plan });
    });
    await reload();
    await choose("Garden news");
    const nobody = gardenCard.getByRole("radio", { name: `Stop it ${alias} currently forwards to nobody.`, exact: true });
    await pick(/^Stop it/);
    await pick(/^One-click request/);
    assert.equal(await nobody.count(), accounts?.length === 0 ? 1 : 0);
    const unproven = `Stop it Its mail has arrived in ${before.login} so far. Mailroom cannot check who gets it now.`;
    assert.equal(await gardenCard.getByRole("radio", { name: unproven, exact: true }).count(), accounts ? 0 : 1);
    await button("Check and approve", bar).click();
    await review.getByText(says).waitFor();
    await review.getByText("Table and single actions").click();
    const facts = (term) => review.locator("dl > div").filter({ has: page.getByText(term, { exact: true }) });
    assert.equal(await facts("Counts for").count(), accounts ? 1 : 0);
    if (accounts) {
      await facts("Uses mail from").getByText(before.login, { exact: true }).waitFor();
      await facts("Counts for").getByText(counts, { exact: true }).waitFor();
    }
    // The page says the same before and after the user opens the review.
    const table = async (scope, stops = stopped) => {
      const old = next(before.login, scope);
      await old.getByText(accounts ? "No longer arrives here" : "Inbox so far", { exact: true }).waitFor();
      await old.getByText(accounts ? "No change" : /^Stops once .* acts, if it still arrives here$/, { exact: true }).waitFor();
      assert.equal(await next(after.login, scope).getByText(/^Stops once .* acts$/).count(), stops);
    };
    await table(review);
    await button("Back to Subscriptions", review).click();
    await table(gardenCard);
    if (accounts) {
      // A rule in the former account moves no message that no longer arrives there.
      await pick(/^File it or keep it/);
      await gardenCard.getByRole("radio", { name: "File it", exact: true }).check();
      await table(gardenCard, 0);
    }
    await button("Undo this choice", gardenCard).click();
    await button(/^Close/, gardenCard).click();
    await page.unrouteAll({ behavior: "wait" });
  }
  await reload();
  check("a request stops a list only where the address forwards now, and the page says when that is nowhere");

  // SimpleLogin moves the sender's own List-Id, and that alone tells these two lists apart.
  const relayedLists = ["offers.relay.example", "updates.relay.example"];
  let named = null;
  await answer("open", (view) => {
    for (const { report, history } of view.accounts) {
      const row = report.rows.find((r) => r.sender === "news@shop.example" && r.shared);
      report.rows.push({
        ...row, id: "relayed-0", list_key: "relayed-0", shared: undefined, list_id: null,
        relayed: { alias, list_id: relayedLists[0] }, list_name: named,
      });
      const list = { recipient: view.accounts[0].account, list_id: null, relayed: { alias, list_id: relayedLists[1] } };
      history.push({
        id: `relayed-${report.rows.length}`, subscription: "relayed-1", sender_key: row.sender, method: "one_click",
        time: row.last_arrival, status: "uncertain", host: null, payload_digest: "", http_status: null,
        success: "unknown", claim: "marked_sent", needs_attention: false, earlier: false,
        events: [{ at: row.last_arrival, source: "user" }], list_key: "relayed-1", list_name: named, list,
      });
    }
    return view;
  });
  await reload();
  for (const id of relayedLists) await list("news@shop.example").filter({ hasText: id }).waitFor();
  await page.getByRole("checkbox", { name: new RegExp(`news@shop\\.example.*${relayedLists[0]}`) }).waitFor();
  named = "Shop letters";
  await reload();
  for (const id of relayedLists) await list(named).filter({ hasText: id }).waitFor();
  await page.getByRole("checkbox", { name: new RegExp(`Shop letters.*${relayedLists[0]}`) }).waitFor();
  await page.unrouteAll({ behavior: "wait" });
  await reload();
  check("two relayed lists of one sender show their own identifiers, from mail and from history, also under one name");

  // One entry for a list with two names in two accounts. The older name has more
  // unread mail, and the message that arrived last names the list.
  const rows = (await open()).accounts.flatMap(({ report }) => report.rows);
  const senders = new Map(rows.map((row) => [row.id, row.sender]));
  const unread = (name) =>
    rows.reduce((sum, r) => sum + (r.list_name === name ? r.unread_volume : 0), 0);
  assert.ok(unread("Garden letters") > unread("Garden news"));
  const garden = list("Garden news");
  assert.equal(await garden.count(), 1);
  assert.equal(
    await group("Worth reviewing").locator(garden).count(),
    1,
    "a list with six unread messages on six days is suggested",
  );
  await garden.getByText("Suggested because 6 messages").waitFor();
  for (const text of ["hello@garden.example", "owner@example.test", "second@example.test"])
    await garden.getByText(text).first().waitFor();
  assert.equal(await bar.count(), 0, "nothing is chosen in advance");

  await choose("Garden news");
  await focused(
    page.getByRole("heading", { name: "What do you want for Garden news?" }),
  );
  assert.equal(await garden.locator("input:checked").count(), 0);
  await pick(/^Stop it/);
  await bar.getByText("Nothing ready to check yet").waitFor();
  await pick(/^One-click request/);
  await bar.getByText("1 choice ready to check").waitFor();
  assert.equal(
    await garden
      .getByRole("table", { name: "Where the next message goes" })
      .getByRole("cell", { name: "Stops once Garden news acts" })
      .count(),
    3,
    "one request reaches the list in both accounts and in the other mailbox",
  );
  for (const name of ["Book corner", "Travel deals", "Music weekly"])
    await list(name).getByRole("checkbox").click();
  await button("One-click request for 3", bar).click();
  await bar.getByText("4 choices ready to check").waitFor();
  await choose("Kitchen club");
  await pick(/^Stop it/);
  await pick("Email");

  await page.getByRole("searchbox", { name: "Search subscriptions" }).fill("kitchen");
  await bar.getByText("5 choices ready to check").waitFor();
  await bar.getByText("4 choices are included, but not shown here.").waitFor();
  assert.ok(!(await bar.getByText(/Garden news/).isVisible()), "names wait behind a count");
  await bar.getByText("Show names").click();
  await bar.getByText(/^Not shown here: .*Garden news/).waitFor();
  await button("Show them", bar).click();
  const all = page.getByRole("checkbox", { name: "All connected accounts" });
  await all.click();
  await bar.getByText(/on hold and not included\./).waitFor();
  await bar.getByText("Show names").click();
  await bar.getByText(/^On hold: .*Garden news/).waitFor();
  await all.click();
  await bar.getByText(/^On hold: .*Garden news/).waitFor();
  assert.equal(
    await bar.getByText("5 choices ready to check").count(),
    0,
    "a choice on hold is not ready to check",
  );
  await button("Use them", bar).click();
  await bar.getByText("5 choices ready to check").waitFor();
  assert.equal(await bar.getByText(/on hold/i).count(), 0);
  check("lists are suggested, opened, chosen one by one and together, and the bar names hidden and held choices");

  // The sender writes the email, so the page shows its spaces and marks what turns text.
  const subject = "unsubscribe \u202etfel\u202c now";
  const body = "Two  spaces\tand a tab\n  and an indent";
  let selections;
  await answer("preview", (plan) => {
    selections = plan.input.selections;
    const mail = plan.previews.flatMap((p) => p.actions).find((a) => a.method === "local_mail");
    Object.assign(mail.copy_card, { subject, body });
    // As if this address forwarded to one connected account and another mailbox.
    const { login } = plan.previews.flatMap((p) => p.actions).find((a) => a.shared).shared.accounts.find((a) => a.account === mail.account);
    mail.reaches = { accounts: [{ account: mail.account, login }], other_mailboxes: ["family@example.test"] };
    return plan;
  });
  await button("Check and approve", bar).click();
  const fact = (term) =>
    review
      .locator("dl > div")
      .filter({ has: page.getByText(term, { exact: true }) })
      .locator("dd bdi");
  assert.equal(await fact("Text").evaluate((node) => node.innerText), body);
  assert.equal(await fact("Subject").textContent(), "unsubscribe U+202EtfelU+202C now");
  await review.getByText(/^This text holds invisible characters/).waitFor();
  const emails = review.locator(".sub-plan > li").filter({ hasText: "Kitchen club" });
  await emails.getByText(/^Mailroom emails Kitchen club .*, which reaches [a-z]+@example\.test\. The request also covers everyone who reads family@example\.test\.$/).waitFor();
  await emails.locator("dl > div").filter({ hasText: "Counts for" }).getByText(/^[a-z]+@example\.test and family@example\.test$/).waitFor();
  await page.unrouteAll({ behavior: "wait" });
  await button("Back to Subscriptions", review).click();
  check("an approval shows the exact spaces of an email and every character that would reorder it");
  check("an approval for one account names the other mailboxes behind its address");

  // A choice belongs to the mail it was made with, so other mail never takes over.
  const music = list("Music weekly");
  const isMusic = (s) => senders.get(s.subscription) === "weekly@music.example";
  const { subscription } = selections.find(isMusic);
  const change = (edit) =>
    answer("open", (view) => {
      edit(view.shared.find((o) => o.accounts.some((a) => a.subscription === subscription)));
      return view;
    });
  // The request goes away first, and then it names the mail of the other account.
  await change((offer) => (offer.methods = []));
  for (const gone of [true, false]) {
    await reload();
    await bar.getByText("1 choice no longer fits. Open the list and choose again.").waitFor();
    await bar.getByText("4 choices ready to check").waitFor();
    await music.getByText("Choose again", { exact: true }).waitFor();
    if (gone) {
      await page.unrouteAll({ behavior: "wait" });
      await change((offer) => {
        offer.accounts.find((a) => a.subscription === subscription).subscription = null;
      });
    }
  }
  await choose("Music weekly");
  await music.getByText("Your choice no longer fits.").waitFor();
  assert.equal(await music.locator("input:checked").count(), 0);
  await pick(/^Stop it/);
  await pick(/^One-click request/);
  await bar.getByText("5 choices ready to check").waitFor();
  assert.equal(await music.getByText("Your choice no longer fits.").count(), 0);
  await button(/^Close/, music).click();
  // Once its mail is gone everywhere, the choice goes too, and the page says so.
  await page.unrouteAll({ behavior: "wait" });
  await answer("open", (view) => {
    for (const { report } of view.accounts)
      report.rows = report.rows.filter((row) => row.sender !== "weekly@music.example");
    return view;
  });
  await reload();
  await page.getByText(/^Your choice for Music weekly is gone/).waitFor();
  await bar.getByText("4 choices ready to check").waitFor();
  await page.unrouteAll({ behavior: "wait" });
  await reload();
  await choose("Music weekly");
  await pick(/^Stop it/);
  await pick(/^One-click request/);
  await button(/^Close/, music).click();
  await bar.getByText("5 choices ready to check").waitFor();
  check("a choice whose mail is gone or takes no request any more asks again and never moves to other mail");

  // The first approval finds that one list changed since the review. The server
  // answers with a review of the rest, which this gets from the server itself.
  let changed = false;
  await page.route(route, async (intercepted) => {
    const { command } = intercepted.request().postDataJSON();
    if (command.action !== "confirm" || changed) return intercepted.fallback();
    changed = true;
    const { input } = command;
    const response = await intercepted.fetch({
      postData: {
        command: {
          action: "preview",
          input: { ...input, selections: input.selections.filter((s) => !isMusic(s)) },
        },
      },
    });
    const set_aside = input.selections
      .filter(isMusic)
      .map((s) => ({ ...s, reason: "changed" }));
    return intercepted.fulfill({
      response,
      json: { review: await response.json(), set_aside },
    });
  });
  // With real mail, macOS asks in its own dialog, and the user can cancel there.
  let polled;
  const pollWhileOpen = new Promise((resolve) => (polled = resolve));
  const asksInDialog = async (intercepted) => {
    const { action } = intercepted.request().postDataJSON().command;
    if (action === "progress")
      polled(intercepted.request().headers()["x-mailroom-passive"]);
    if (action !== "confirm") return intercepted.fallback();
    assert.equal(await pollWhileOpen, "1", "a waiting dialog does not count as activity");
    return intercepted.fulfill({
      status: 422,
      json: { error: "Confirmation cancelled", code: "approval_cancelled" },
    });
  };
  await page.route(route, asksInDialog);
  let inDialog = true;
  await answer("preview", (plan) =>
    inDialog
      ? { ...plan, confirmation: { ...plan.confirmation, summary: {} } }
      : plan,
  );
  await button("Check and approve", bar).click();
  await review.getByText(/^macOS then asks you once more in its own dialog/).waitFor();
  await review.getByRole("checkbox", { name: /^Send the listed emails/ }).click();
  await button("Approve 5 actions", review).click();
  await page.getByText(/^The approval was cancelled or timed out/).waitFor();
  await bar.getByText("5 choices ready to check").waitFor();
  check("an approval that the user cancels in the macOS dialog does nothing and keeps the choices");
  await page.unroute(route, asksInDialog);
  inDialog = false;
  await button("Check and approve", bar).click();
  await focused(review.getByRole("heading", { name: "Check 5 actions" }));
  assert.equal(await review.getByText(/its own dialog/).count(), 0);
  await review.getByText("Mailroom contacts no one and opens nothing.").waitFor();
  await review.getByText(/^Mailroom asks Garden news with one click/).waitFor();
  // Both accounts approve the shared request, and it shows once.
  const shared = review.locator(".sub-plan > li").filter({ hasText: "Garden news" });
  await shared.getByText(new RegExp(`stop its mail to ${alias}, which reaches ${both}\\. The request also covers everyone who reads`)).waitFor();
  await shared.getByText("Table and single actions").click();
  assert.equal(await shared.locator(".sub-facts").count(), 1);
  await shared.locator("dl > div").filter({ hasText: "Accounts" }).getByText(new RegExp(both)).waitFor();
  await shared.locator("dl > div").filter({ hasText: "Counts for" }).waitFor();
  const kitchen = review.locator(".sub-plan > li").filter({ hasText: "Kitchen club" });
  for (const [term, value] of [
    ["Sender", "club@kitchen.example"],
    ["Receiving address", "team@home.example.test"],
    ["To", "leave@kitchen.example"],
    ["Subject", "unsubscribe"],
  ])
    await kitchen
      .locator("dl > div")
      .filter({ has: page.getByText(term, { exact: true }) })
      .getByText(value, { exact: true })
      .waitFor();
  const approve = button(/^Approve [45] actions$/, review);
  const mail = review.getByRole("checkbox", { name: /^Send the listed emails/ });
  await approve.click();
  await review.getByText("Confirm the emails first").waitFor();
  await focused(mail);
  await mail.click();
  await approve.click();
  await focused(
    review.getByRole("group", { name: /^Something changed since your review/ }),
  );
  await review
    .getByText(/^Music weekly, .*: The list from Music weekly changed after your review\.$/)
    .waitFor();
  await button("Approve 4 actions", review).waitFor();
  assert.equal(await mail.isChecked(), false, "a changed review asks again");
  await page.unrouteAll({ behavior: "wait" });
  await mail.click();
  await approve.click();

  await running.waitFor();
  await focused(running.getByRole("heading", { level: 2 }));
  // The page has no record of the request yet, and still names both accounts.
  await running.getByText(new RegExp(`^${both}$`)).first().waitFor();
  assert.equal(await group("In progress or done").locator(garden).count(), 0);
  await button("Stop here").click();
  await running.getByText("Mailroom stops after the current request.").waitFor();
  await running.waitFor({ state: "detached" });
  await batch.getByRole("heading", { name: /^[23] of 4 still to do$/ }).waitFor();
  await batch.getByRole("heading", { name: "Did not go out" }).waitFor();
  await batch.getByText(/^You stopped .*Nothing has changed since then\.$/).waitFor();
  await page.screenshot({ path: join(artifacts, "subscriptions-stopped.png"), fullPage: true });
  check("a changed review asks again, and a running batch stops after the current request");

  // The unfinished work says why Mailroom held the email back.
  for (const [field, value, text] of [
    ["changed", "sender_unproven", /^You stopped .*Something has changed since then\. No test message proves/],
    ["reason", "sender_unproven", /^No test message proves that Mailroom can send from/],
  ]) {
    await answer("open", (view) => {
      const mails = view.accounts
        .flatMap((a) => a.history)
        .filter((r) => r.method === "local_mail");
      const held = view.batches[0].actions.find(
        (a) => a.open && mails.some((r) => r.id === a.entry),
      );
      held[field] = value;
      return view;
    });
    await reload();
    await batch.getByText(text).waitFor();
    await page.unrouteAll({ behavior: "wait" });
  }

  // The stopped batch is still there after the page was closed.
  await page.reload();
  await page.locator("h1").waitFor();
  await navigate("Subscriptions");
  await button("Leave the rest", batch).waitFor();
  const left = await batch.locator(".sub-part").filter({ hasText: "Did not go out" }).getByRole("listitem").count();
  const asked = page.waitForRequest(
    (r) =>
      r.url().endsWith("subscription-review") &&
      r.postDataJSON().command.action === "preview",
  );
  await button(`Check ${left} and continue`, batch).click();
  assert.equal(
    (await asked).postDataJSON().command.input.selections.length,
    left,
    "exactly the open requests come back",
  );
  await mail.click();
  await button(`Approve ${left} actions`, review).click();
  await running.waitFor();
  await running.waitFor({ state: "detached", timeout: 15000 });
  const title = await batch.getByRole("heading", { name: /^\d done, \d needs? you$/ }).textContent();
  await page.getByRole("status").getByText(title).waitFor({ state: "attached" });
  await group("In progress or done").locator(garden).waitFor();
  const deadline = garden.getByText(/^You're done for now\. A new message after .+ moves this list/);
  await deadline.waitFor();
  // A Keep ends the follow-up, so the page names no date any more.
  await answer("open", (view) => {
    for (const { report } of view.accounts)
      for (const row of report.rows)
        if (row.follow_up_request && row.list_id?.includes("garden")) row.follow_up = "kept";
    return view;
  });
  await reload();
  await garden.getByText(/^You keep mail from Garden news .*expects new messages\.$/).waitFor();
  assert.equal(await garden.getByText(/done for now|Needs attention/).count(), 0);
  await page.unrouteAll({ behavior: "wait" });
  await reload();
  await deadline.waitFor();
  await button("Close", batch).click();
  assert.equal(await batch.count(), 0);

  const travel = list("Travel deals");
  await group("Needs attention").locator(travel).waitFor();
  await travel.getByText("Did Travel deals get your request?").waitFor();
  // Both accounts count their copies, and the workspace counts each request once.
  const { value: overview } = await api("overview", {});
  const copies = overview.accounts.reduce((sum, a) => sum + a.uncertain_actions, 0);
  assert.ok(overview.uncertain_actions > 0 && overview.uncertain_actions < copies);
  await navigate("Activity & undo");
  await page
    .locator(".stat")
    .filter({ hasText: "Needs attention", visible: true })
    .getByText(String(overview.uncertain_actions), { exact: true })
    .waitFor();
  await navigate("Subscriptions");
  check("a request that two accounts share counts once in the workspace");
  await button("No, mark not sent", travel).click();
  await group("Needs attention").locator(travel).waitFor({ state: "detached" });
  // Nothing proves that it was not sent, so the next request says so until it is approved.
  const doubt = /^You marked your request to stop mail from Travel deals .* as not sent, but Mailroom cannot confirm that/;
  await travel.getByText(doubt).waitFor();
  await choose("Travel deals");
  await travel.locator(".sub-card").getByText(doubt).waitFor();
  assert.equal(await travel.getByText(doubt).count(), 1);
  await pick(/^Stop it/);
  await pick(/^One-click request/);
  await button("Check and approve", bar).click();
  await review.getByText(doubt).waitFor();
  await button("Approve 1 action", review).click();
  await batch.getByRole("heading", { name: "0 done, 1 needs you" }).waitFor({ timeout: 10000 });
  await button("Close", batch).click();
  await travel.getByText("Did Travel deals get your request?").waitFor();
  await button("Yes, mark sent", travel).click();
  await group("In progress or done").locator(travel).waitFor();
  await button(/^Choose for Travel deals,/).click();
  await travel.getByText("History", { exact: true }).click();
  await travel.getByText("Marked sent by you", { exact: true }).waitFor();
  assert.equal(await travel.locator(".sub-history > li").count(), 3, "each request shows once");
  await travel.locator(".sub-history").getByText(new RegExp(`^Your request for ${alias} covers ${both} and`)).first().waitFor();
  for (const { history } of (await open()).accounts)
    assert.deepEqual(
      history.filter((r) => r.sender_key === "deals@travel.example").map((r) => r.claim).sort(),
      ["marked_not_sent", "marked_sent", "not_sent"],
      "the user settles a shared request in every account at once",
    );
  check("a stopped batch is checked again after a reload, says who is done, and the user settles the unknown outcome");
  check("a request marked as not sent warns about a second one in the list, the card and the review");

  const book = list("Book corner");
  await book.getByText("Book corner refused the request.").waitFor();
  await button("Finish on the site of Book corner", book).click();
  await button("Approve 1 action", review).click();
  await page.getByRole("heading", { name: "Finish these yourself" }).waitFor();
  const uri = await page.locator(".sub-cards code").textContent();
  await page.evaluate(() => {
    navigator.clipboard.writeText = (text) =>
      new Promise((resolve, reject) => Object.assign(window, { copied: { text, resolve, reject } }));
  });
  await button("Copy link").click();
  await page.waitForFunction(() => window.copied);
  assert.equal(await page.getByText("Link copied.").count(), 0, "the copy is not over yet");
  await page.evaluate(() => window.copied.reject(new DOMException("", "NotAllowedError")));
  await page.getByRole("alert").getByText(/^The link could not be copied\./).waitFor();
  assert.equal(await page.getByText("Link copied.").count(), 0);
  await page.locator(".sub-cards code").getByText(uri, { exact: true }).waitFor();
  await button("Copy link").click();
  await page.waitForFunction((text) => window.copied.text === text, uri);
  await page.evaluate(() => window.copied.resolve());
  await page.getByRole("status").getByText("Link copied.").waitFor();
  assert.equal(await page.getByText(/^The link could not be copied\./).count(), 0);
  check("the page says that a link is copied only once it is, and says when it is not");
  assert.equal(
    await page.getByRole("link", { name: "Open link" }).count(),
    0,
    "an invented link opens nothing",
  );
  await button("Dismiss for Book corner").click();
  await group("Needs attention").waitFor({ state: "detached" });
  check("a refused request leads to the sender's own site, and Dismiss settles it");

  // The demo interrupts the batch with this list once.
  const shop = list("news@shop.example").filter({ hasText: `to ${alias}` });
  // Both requests are for the alias, so they go through the same account. Requests go
  // out in the order of the lists, and Music has to come first.
  await answer("open", (view) => {
    for (const { report } of view.accounts)
      report.rows.sort(
        (a, b) => (b.sender === "weekly@music.example") - (a.sender === "weekly@music.example"),
      );
    return view;
  });
  await reload();
  await choose("Music weekly");
  await pick(/^Stop it/);
  await pick(/^One-click request/);
  await shop.getByRole("checkbox").click();
  await button("One-click request for 1", bar).click();
  await page.unrouteAll({ behavior: "wait" });
  await button("Check and approve", bar).click();
  await button("Approve 2 actions", review).click();
  await button("Continue with 2", batch).waitFor();
  await batch.getByText(/^Mailroom was interrupted\..* Nothing has changed since then\.$/).waitFor();
  // Mailroom would set a changed request aside, so only the others can continue.
  for (const [count, texts] of [
    [1, ["Continue with 1", "Check 1 again"]],
    [2, ["Check 2 and continue", "Leave the rest"]],
  ]) {
    await answer("open", (view) => {
      const { actions } = view.batches.at(-1);
      const entries = [...new Set(actions.map((a) => a.entry))].slice(0, count);
      for (const action of actions.filter((a) => entries.includes(a.entry)))
        Object.assign(action, { changed: "changed", can_continue: false });
      return view;
    });
    await reload();
    for (const text of texts) await button(text, batch).waitFor();
    assert.equal(await batch.locator(".actions").getByRole("button").count(), 2);
    await page.unrouteAll({ behavior: "wait" });
  }
  // One of the accounts is gone. The other one still names the list and its request.
  await answer("open", (view) => {
    const { actions } = view.batches.at(-1);
    const [gone, ...others] = actions.filter((a) => a.entry === actions[0].entry);
    Object.assign(gone, { changed: "changed", can_continue: false });
    for (const field of ["subscription", "open"]) delete gone[field];
    for (const other of others) Object.assign(other, { changed: "changed", can_continue: false });
    return view;
  });
  await reload();
  await batch.getByText(/Something has changed since then\. The list from Music weekly changed/).waitFor();
  const gone = async (shared) => {
    const checked = page.waitForRequest(
      (r) => r.url().endsWith("subscription-review") && r.postDataJSON().command.action === "preview",
    );
    await button("Check 1 again", batch).click();
    const [again, ...none] = (await checked).postDataJSON().command.input.selections;
    assert.deepEqual([again.shared, again.method, none], [shared, "one_click", []]);
    await page.getByText(/^The approval was cancelled or timed out/).waitFor();
  };
  const cancelled = { status: 422, json: { error: "Confirmation cancelled", code: "approval_cancelled" } };
  await page.route(route, (intercepted) =>
    intercepted.request().postDataJSON().command.action === "preview"
      ? intercepted.fulfill(cancelled)
      : intercepted.fallback(),
  );
  await gone(true);
  // The account that is left has a request of its own, and nobody to share it with.
  await answer("open", (view) => {
    const { actions } = view.batches.at(-1);
    const [removed, ...others] = actions.filter((a) => a.entry === actions[0].entry);
    delete removed.subscription;
    for (const action of [removed, ...others]) Object.assign(action, { changed: "changed", can_continue: false });
    view.accounts = view.accounts.filter((a) => a.account !== removed.account);
    for (const { report } of view.accounts)
      for (const row of report.rows.filter((r) => r.shared)) {
        delete row.shared;
        row.methods.push("one_click");
      }
    view.shared = [];
    return view;
  });
  await reload();
  await gone(undefined);
  await page.unrouteAll({ behavior: "wait" });
  await reload();
  await button("Continue with 2", batch).waitFor();
  await answer("open", (view) => {
    const each = view.batches.at(-1);
    // As if the user approved it ten minutes earlier.
    each.approved_at -= 600;
    each.approval_ends_at -= 600;
    for (const action of each.actions)
      Object.assign(action, {
        state: "not_sent",
        reason: "approval_expired",
        can_continue: false,
      });
    return view;
  });
  await reload();
  await button("Check 2 and continue", batch).waitFor();
  assert.equal(await button(/^Continue with/, batch).count(), 0);
  await page.unrouteAll({ behavior: "wait" });
  await reload();
  await button("Continue with 2", batch).click();
  await batch.getByRole("heading", { name: "All done" }).waitFor({ timeout: 10000 });
  await button("Close", batch).click();
  await group("In progress or done").locator(music).waitFor();
  check("an interrupted batch continues with what has not changed, and the rest is checked again");

  const alex = list("alex@people.example").first();
  await alex.getByRole("checkbox").click();
  await button("Keep 1", bar).click();
  await button("Check and approve", bar).click();
  await button("Approve 1 action", review).click();
  await group("In progress or done").locator(alex).waitFor();
  // A Keep from an earlier version covers nothing, so it only shows in the history.
  await answer("open", (view) => {
    for (const { history } of view.accounts)
      for (const record of history.filter((r) => r.claim === "kept"))
        record.earlier = true;
    return view;
  });
  await reload();
  // Each account has an entry of this sender, and neither shows a Keep now.
  await group("Everything else").locator(list("alex@people.example")).nth(1).waitFor();
  assert.equal(await button(/^Clear Keep for/).count(), 0);
  await page.unrouteAll({ behavior: "wait" });
  await reload();
  await button(/^Clear Keep for alex@people\.example/).click();
  await page.getByText("Keep cleared.", { exact: true }).waitFor();
  assert.equal(await button(/^Clear Keep for/).count(), 0);
  check("a kept list says so, its Keep is cleared, and one from an earlier version has no effect");

  // What the page shows for real accounts, where Mailroom sends nothing yet.
  await answer("open", (view) => {
    view.synthetic = false;
    view.requests_refused = "trial_pending";
    view.journal_unreadable = true;
    view.batches = [];
    for (const { report } of view.accounts)
      for (const row of report.rows)
        if (row.follow_up_request && row.list_id?.includes("garden"))
          row.follow_up = "needs_attention";
    return view;
  });
  await reload();
  await page
    .getByText(/^Mailroom sends no real request and changes no real rule yet\. .*You can still save what you want/)
    .waitFor();
  await page.getByText(/^Mailroom could not read its notes/).waitFor();
  await group("Needs attention").locator(garden).waitFor();
  await button("Finish on the site of Garden news", garden).waitFor();
  assert.equal(await garden.getByText("You're done for now").count(), 0);
  await garden.getByText("Other options").click();
  assert.equal(
    await button("Send a one-click request", garden).count(),
    0,
    "the page offers no request that the server refuses",
  );
  const books = list("Book corner");
  await button(/^Choose/, books).click();
  await pick(/^Stop it/);
  assert.ok(await page.getByRole("radio", { name: /^One-click request/ }).isDisabled());
  await button("Undo this choice").click();
  await button(/^Close/, books).click();
  await page.unrouteAll({ behavior: "wait" });
  await reload();
  await page.getByText(/^Mailroom sends no real request and/).waitFor({ state: "detached" });
  check("late mail needs attention, and the page says why it sends no real request");

  // A rule of an earlier version shows in each account until the user removes it.
  const places = ["owner@example.test", "second@example.test"];
  const place = (name) => garden.getByRole("group", { name, exact: true });
  const saves = (name) =>
    garden.getByText(`${name}: Mailroom saved a filing rule for mail from Garden news`);
  const older = "Stop the older rule that marks mail read";
  const approveAll = async (effect) => {
    await button("Check and approve", bar).click();
    await review.getByText(effect).waitFor();
    await button(/^Approve \d actions?$/, review).click();
    await batch.getByRole("heading", { name: "All done" }).waitFor();
    await button("Close", batch).click();
  };
  // The list writes its name in two ways, and each older rule names one of them. The
  // first one, for the newest mail, names the list once its mail is gone.
  const preview = await api("subscription-review", {
    command: {
      action: "preview",
      input: {
        as_of: Math.floor(Date.now() / 1000),
        selections: (await open()).accounts.flatMap(({ account, report }) =>
          report.rows
            .filter((r) => r.sender.endsWith("@garden.example") && r.methods.includes("mute"))
            .sort((a, b) => b.last_arrival - a.last_arrival)
            .map((r) => ({ account, subscription: r.id, method: "mute" })),
        ),
        folders: { personal: "Newsletters", business: "Newsletters" },
      },
    },
  });
  assert.equal(preview.status, 200, JSON.stringify(preview.value));
  const muted = await api("subscription-review", {
    command: {
      action: "confirm",
      input: preview.value.input,
      receipt: preview.value.receipt,
      confirmation_action: preview.value.confirmation_action,
      mail_confirmation_action: null,
    },
  });
  assert.equal(muted.status, 200, JSON.stringify(muted.value));
  await reload();
  const cell = (name) => garden.getByRole("cell", { name });
  for (const name of places) await saves(name).waitFor();
  assert.ok((await open()).accounts.every((a) => Object.keys(a.mutes).length === 2));
  await choose("Garden news");
  assert.equal(
    await cell("Your filing rule is saved. Mailroom cannot confirm that your provider runs it.").count(),
    2,
    "a saved rule proves nothing about the provider",
  );
  assert.equal(await cell(/marked read/).count(), 0);
  await button(/^Close/, garden).click();
  // Without its mail, the list says so and keeps the name its last message gave it.
  const withoutGarden = (view) => {
    for (const { report } of view.accounts)
      report.rows = report.rows.filter((r) => !r.sender.endsWith("@garden.example"));
    return view;
  };
  await answer("open", withoutGarden);
  await reload();
  await list("garden news").getByText(/^You're done for now\. This list had no mail/).waitFor();
  await page.unrouteAll({ behavior: "wait" });
  // New mail in the inbox needs a look at the rule in each account.
  await answer("open", (view) => {
    for (const { report } of view.accounts)
      for (const row of report.rows)
        if (row.follow_up_request && row.list_id?.includes("garden"))
          row.follow_up = "reached_inbox";
    return view;
  });
  await reload();
  await garden.getByText("New mail from Garden news is in your inbox.", { exact: true }).waitFor();
  await button(`Check the rule in ${places[1]}`, garden).waitFor();
  await button(`Check the rule in ${places[0]}`, garden).click();
  await page.locator('[data-setup-target="filing"]').and(page.locator(":focus")).waitFor();
  await page.unrouteAll({ behavior: "wait" });
  await button("Back to subscriptions").first().click();
  await saves(places[0]).waitFor();
  await choose("Garden news");
  await pick(/^Decide for each account/);
  // A new rule can replace the older one, which still says what it does.
  await place(places[0]).getByRole("radio", { name: "File it" }).waitFor();
  await place(places[0]).getByRole("radio", { name: older }).check();
  await approveAll(/^Mailroom deletes its 2 filing rules for /);
  await saves(places[0]).waitFor({ state: "detached" });
  await saves(places[1]).waitFor();
  // A rule stays removable when a later scan finds no mail of its list.
  await answer("open", withoutGarden);
  await reload();
  const filed = page.locator(".sub-list").filter({ hasText: "Mailroom saved a filing rule" });
  await button(/^Choose for/, filed).click();
  await filed.getByText("This list has no mail in your last scan.").waitFor();
  await filed.getByRole("radio", { name: older }).check();
  await approveAll(/^Mailroom deletes its 2 filing rules for /);
  assert.ok((await open()).accounts.every((a) => Object.keys(a.mutes).length === 0));
  await page.unrouteAll({ behavior: "wait" });
  await reload();
  check("a filing rule of an earlier version shows, can be removed and stays removable without current mail");

  // More lists than a group shows at first, by unread mail.
  await answer("open", (view) => {
    const { report } = view.accounts[0];
    const row = report.rows.find((r) => r.sender === "alex@people.example");
    for (let i = 0; i < 30; i++)
      report.rows.push({
        ...row,
        id: `extra-${i}`,
        list_key: `extra-${i}`,
        list_name: `Extra ${i}`,
        sender: `extra-${i}@people.example`,
        domain: "extra.example",
        unread_volume: 1000 - i,
      });
    return view;
  });
  await reload();
  const search = page.getByRole("searchbox", { name: "Search subscriptions" });
  const tick = (name) => list(name).getByRole("checkbox");
  await search.fill("Extra 29");
  await tick("Extra 29").click();
  await bar.getByText("1 ticked list:").waitFor();
  await search.fill("");
  await list("Extra 29").waitFor({ state: "detached" });
  await tick("Extra 0").click();
  await bar.getByText("1 ticked list:").waitFor();
  await button("Keep 1", bar).click();
  await bar.getByText("1 choice ready to check").waitFor();
  await search.fill("Extra 29");
  assert.ok(await tick("Extra 29").isChecked(), "a tick out of sight stays");
  await search.fill("");
  check("a bulk edit changes only the ticked lists that the page shows");

  await navigate("Senders");
  const table = page.locator(".senders-table").filter({ visible: true });
  await table.locator('tbody tr input[type="checkbox"]').first().check();
  await button("Manage subscriptions").click();
  await page.getByText("1 sender focused from Senders").waitFor();
  await bar.getByText("1 choice is included, but not shown here.").waitFor();
  await button("Show them", bar).click();
  await group("Your choices").locator(list("Extra 0")).waitFor();
  assert.equal(await page.getByText("focused from Senders").count(), 0);
  // A group shows 25 lists at first, so the last of 26 choices needs the bar.
  for (let i = 1; i <= 25; i++) await tick(`Extra ${i}`).click();
  await button("Keep 25", bar).click();
  await bar.getByText("26 choices ready to check").waitFor();
  await bar.getByText("1 choice is included, but not shown here.").waitFor();
  assert.equal(await list("Extra 25").count(), 0);
  await button("Show them", bar).click();
  await group("Your choices").locator(list("Extra 25")).waitFor();
  assert.equal(await bar.getByText(/not shown here/).count(), 0);
  await page.unrouteAll({ behavior: "wait" });
  await reload();
  await page.getByText(/^Your choice for Extra 0, .+ is gone/).waitFor();
  check("the bar brings back choices that a filter or a long group hides");

  // A Keep in one account holds the shared request back until the user clears it.
  await choose("Garden news");
  await pick(/^Decide for each account/);
  await place(places[1]).getByRole("radio", { name: "Keep" }).check();
  await approveAll(/^Mailroom notes that you keep Garden news in second@example\.test\./);
  await choose("Garden news");
  assert.ok(await garden.getByRole("radio", { name: /^Stop it/ }).isDisabled());
  await button(`Clear Keep in ${places[1]}`, garden.locator(".sub-why")).waitFor();
  await button(/^Clear Keep for Garden news/, garden).click();
  await page.getByText("Keep cleared.", { exact: true }).waitFor();
  check("a Keep in one account holds the request for all accounts back until the user clears it");

  // Recent actions show a shared request once, with both accounts.
  await navigate("Activity & undo");
  const sent = page.locator(".activity-row").filter({ hasText: "deals@travel.example" });
  await sent.first().getByText(new RegExp(both)).waitFor();
  assert.equal(await sent.count(), 3, "one row for each attempt, whatever accounts it covers");
  await navigate("Subscriptions");
  check("a shared request is one action in the history and in the recent actions, and settling it counts for every account");

  // Names in another script or without any space, and many choices on a small screen.
  const long = "Newsletterabonnementsverwaltung".repeat(5);
  const hebrew = "\u05de\u05d1\u05e6\u05e2\u05d9 \u05e7\u05d9\u05e5";
  await answer("open", (view) => {
    for (const { report } of view.accounts)
      report.rows.forEach((row, i) => {
        row.list_name = i === 0 ? hebrew : `${long}${i}`;
      });
    return view;
  });
  const size = page.viewportSize();
  await page.setViewportSize({ width: 320, height: 640 });
  await reload();
  await page.getByRole("heading", { name: hebrew, level: 3 }).locator("bdi").first().waitFor();
  for (const tick of await page.locator(".sub-list").getByRole("checkbox").all())
    await tick.click();
  await button(/^Keep \d+$/, bar).click();
  // The bar at its fullest: every choice on hold and named, and ticked lists.
  await all.click();
  await all.click();
  for (const tick of (await page.locator(".sub-list").getByRole("checkbox").all()).slice(0, 3))
    await tick.click();
  await bar.getByText("Show names").click();
  await bar.getByText(/^On hold: /).waitFor();
  const { height } = await box(bar);
  assert.ok(height <= 400, `the bar leaves room for the lists, not ${height}px`);
  const controls = await page.locator(".sub-list").getByRole("button").all();
  assert.ok(controls.length > 10);
  for (const control of controls) {
    await control.evaluate((node) => node.focus());
    const [{ bottom }, { top }] = [await box(control), await box(bar)];
    assert.ok(bottom <= top, "the bar never covers the focused control");
  }
  await button("Use them", bar).click();
  await button("Check and approve", bar).click();
  await review.locator(".sub-plan h3 bdi").filter({ hasText: hebrew }).first().waitFor();
  await review.locator(".sub-plan p bdi").filter({ hasText: hebrew }).first().waitFor();
  assert.ok(
    await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth),
    "a long name wraps in the review",
  );
  await button("Back to Subscriptions", review).click();
  assert.ok(
    await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth),
    "a long name wraps in the lists",
  );
  await page.unrouteAll({ behavior: "wait" });
  await page.setViewportSize(size);
  await page.reload();
  await page.locator("h1").waitFor();
  for (const { account } of (await open()).accounts)
    await api("subscription-setup", { account, command: { action: "disconnect_alias_provider" } });
  check("names keep their direction and wrap, and the bar never covers the focused control at 320 pixels");
}

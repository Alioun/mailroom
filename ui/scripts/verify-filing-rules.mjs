import assert from "node:assert/strict";
import { join } from "node:path";

const route = "**/api/accounts/subscription-review";
const own = "owner@example.test";
const gmail = "second@example.test";

/** Files new mail of the invented lists, with the rules of the made-up mailbox. */
export async function verifyFilingRules({
  page,
  navigate,
  check,
  artifacts,
  language,
  noOverflow,
}) {
  const button = (name, scope = page) =>
    scope.getByRole("button", { name, exact: typeof name === "string" });
  const list = (name) =>
    page.locator(".sub-list").filter({
      has: page.getByRole("heading", { name, level: 3, exact: true }),
    });
  const rule = (name, status) =>
    list(name).locator(`.filing-rule${status ? `[data-filing="${status}"]` : ""}`);
  const bar = page.getByRole("region", { name: "Your choices", exact: true });
  const batch = page.locator(".sub-batch");
  const review = page.locator(".sub-review");
  const place = (name, login) => list(name).getByRole("group", { name: login, exact: true });
  const radio = (scope, name) => scope.getByRole("radio", { name, exact: true });
  const shot = async (name, scope = page) => {
    if (scope === page) await page.evaluate(() => scrollTo(0, 0));
    await scope.screenshot({
      path: join(artifacts, `filing-${name}.png`),
      ...(scope === page && { fullPage: true }),
    });
  };
  /** Changes the next answers of one command before the page sees them. */
  const answer = (action, change) =>
    page.route(route, async (intercepted) => {
      if (intercepted.request().postDataJSON().command.action !== action)
        return intercepted.fallback();
      const response = await intercepted.fetch();
      return intercepted.fulfill({ response, json: change(await response.json()) });
    });
  const reload = async (name = "Refresh") => {
    const opened = page.waitForResponse(
      (r) =>
        r.url().endsWith("subscription-review") &&
        r.request().postDataJSON().command.action === "open",
    );
    await button(name).click();
    await opened;
  };
  const real = async () => {
    await page.unrouteAll({ behavior: "wait" });
    await reload();
  };
  const openCard = async (label) => {
    const closed = button(label);
    if (await closed.count()) await closed.click();
  };
  const choose = async (name) => {
    await openCard(new RegExp(`^Choose for ${name}(,|$)`));
    await list(name).getByRole("radio", { name: /^(Decide for each account|File it or keep it)/ }).check();
  };
  /** Opens a select and picks one entry. */
  const select = async (scope, option) => {
    await scope.getByRole("combobox", { name: "Folder", exact: true }).click();
    await page.getByRole("option", { name: option, exact: true }).click();
  };
  const approve = async () => {
    await button(/^Approve \d+ actions?$/, review).click();
    await button("Close", batch).click();
  };
  /** The page moves the focus after a change, so it can arrive a moment later. */
  const focused = (locator, why) =>
    locator
      .and(page.locator(":focus"))
      .waitFor({ state: "attached", timeout: 5000 })
      .catch(() => assert.fail(why));
  const more = async (block, action) => {
    await block.getByText("Other options").click();
    await button(new RegExp(`^${action}: `), block).click();
  };
  const undo = (name) => button("Undo this choice", list(name)).click();

  // The page can still show an answer that an earlier check changed.
  await navigate("Subscriptions");
  await reload();
  await list("Garden news").waitFor();

  // The card suggests one folder, takes a new name and needs one before it is ready.
  await choose("Garden news");
  const inOwn = place("Garden news", own);
  const inGmail = place("Garden news", gmail);
  await radio(inOwn, "Leave as is").focus();
  await page.keyboard.press("ArrowRight");
  assert.ok(await radio(inOwn, "File it").isChecked(), "the arrow keys pick an option");
  await inOwn.getByRole("combobox", { name: "Folder", exact: true }).getByText("Newsletters (new)").waitFor();
  const now = list("Garden news").getByRole("table", { name: "Where the next message goes" });
  // Nothing proves here that the alias still forwards to the account.
  // Only the review can say whether one of the user's rules acts before the new one.
  await now.getByRole("cell", { name: "If it still arrives here: Newsletters, unread, unless one of your rules acts first", exact: true }).waitFor();
  await select(inOwn, "Another new folder…");
  const name = inOwn.getByRole("textbox", { name: "Name of the new folder" });
  await name.focus();
  await page.keyboard.press("Tab");
  await inOwn.getByText("Enter a name first.").waitFor();
  assert.equal(await name.getAttribute("aria-invalid"), "true");
  await bar.getByText("Nothing ready to check yet").waitFor();
  await bar.getByText("1 list still needs a folder name and is not included.").waitFor();
  await name.fill("Garden/News");
  await bar.getByText("1 choice ready to check").waitFor();
  await radio(inGmail, "File it").check();
  await inGmail.getByText(/^You set up the filter in Gmail yourself\./).waitFor();
  await shot("card", list("Garden news"));
  check("the card suggests a folder for new mail, takes a new one and asks for its name");

  // One rule of the user already files this list, so only an exception can do it.
  await choose("Book corner");
  await radio(place("Book corner", own), "File it").check();
  await button("Check and approve", bar).click();
  await review.getByText(/Your rule “Reading” files this mail in Books\./).waitFor();
  await review
    .getByText(
      `Mailroom files new mail from Garden news to alias@home.example.test in ${own} under Garden/News and leaves it unread, if any still arrives there.`,
    )
    .waitFor();
  await review.getByText("Mailroom creates the new folder Garden/News first.").waitFor();
  await review.getByText("You create the new label Newsletters.").waitFor();
  assert.equal(await review.getByText(/^This is an exception\./).count(), 0);
  await button(/^Make an exception for /, review).click();
  await review.getByText(/^This is an exception\. The rule runs before your own rules/).waitFor();
  assert.equal(await review.getByText("Not in this review").count(), 0);
  await shot("review");
  await approve();
  await rule("Garden news", "active").getByText("New mail from Garden news goes to Garden/News and stays unread, if any still arrives here.").waitFor();
  await rule("Book corner", "active").waitFor();
  check("the review names account, folder, new folder and exception, and the page then shows what runs");

  // Mailroom cannot see filters in Gmail, so the user follows the steps and says so.
  const guided = rule("Garden news", "needs_setup");
  await guided.getByText("list:(news.garden.example) deliveredto:(alias@home.example.test)", { exact: true }).waitFor();
  assert.equal(await guided.getByRole("listitem").count(), 8);
  await shot("steps", guided);
  await button(/^The steps are done: /, guided).click();
  const noted = rule("Garden news", "set_up_unverified");
  await focused(noted, "the focus moves to the rule that the user noted");
  await noted.getByText(/so this stays unconfirmed\./).waitFor();
  await noted.getByText("What the filter should do").click();
  await noted.getByText("list:(news.garden.example) deliveredto:(alias@home.example.test)", { exact: true }).waitFor();
  check("Gmail shows the exact filter and its steps, and stays unconfirmed once the user did them");

  // Nothing ever proved that this filter runs, so no text says that it does.
  await choose("Garden news");
  await radio(inGmail, "Change the folder").check();
  await button("Check and approve", bar).click();
  const already = page.getByText(/Your filter should already file mail from Garden news in Newsletters\./);
  await already.waitFor();
  await undo("Garden news");
  await already.waitFor({ state: "detached" });
  await more(noted, "Stop filing");
  await review.getByText(/If it runs, it keeps filing what arrives until then\.$/).waitFor();
  await review.getByText("Table and single actions").click();
  await review.getByRole("cell", { name: "If it still arrives here: Newsletters, if your filter runs", exact: true }).waitFor();
  await approve();
  const removal = rule("Garden news", "needs_removal");
  await removal.getByText(/^If the filter runs, new mail goes to Newsletters until then, if any still arrives here\./).waitFor();
  for (const value of ["list:(news.garden.example) deliveredto:(alias@home.example.test)", "Newsletters"])
    await removal.getByRole("listitem").getByText(value, { exact: true }).waitFor();
  await shot("removal", removal);
  await button(/^The steps are done: /, removal).click();
  const gone = rule("Garden news", "removed_unverified");
  await focused(gone, "the focus moves to the filter that the user deleted");
  await button(/^Forget the rule: /, gone).click();
  await gone.waitFor({ state: "detached" });
  await focused(button(/^Choose for Garden news/), "the focus moves to the list of a forgotten rule");
  check("a filter that only the user noted may run or not, and the focus follows its steps");

  // The demo loses the answer to the first change of this list.
  await choose("Travel deals");
  await radio(place("Travel deals", own), "File it").check();
  await button("Check and approve", bar).click();
  await approve();
  const unknown = rule("Travel deals", "outcome_unknown");
  await unknown.getByText("Did mailbox.org save the rule for Travel deals?").waitFor();
  await button(/^Check the rule: /, unknown).click();
  await rule("Travel deals", "active").waitFor();
  await focused(rule("Travel deals", "active"), "the focus moves to the rule that the check settled");
  check("a change without an answer asks for a check, and the check settles it");

  // Someone changes this rule at the provider, and Mailroom leaves it alone.
  await choose("Kitchen club");
  await radio(place("Kitchen club", own), "File it").check();
  await button("Check and approve", bar).click();
  await approve();
  await button(/^Check again: /, rule("Kitchen club", "active")).click();
  const edited = rule("Kitchen club", "edited");
  await edited.getByText("Only at mailbox.org").waitFor();
  assert.match(await edited.locator("pre").last().textContent(), /Recipes/);
  await shot("edited", edited);
  await answer("forget_filing", (view) => {
    const rows = view.accounts.flatMap(({ report }) => report.rows);
    const { list_key } = rows.find((row) => row.sender.endsWith("@kitchen.example"));
    const other = (item) => item.list_key !== list_key;
    for (const account of view.accounts) {
      account.report.rows = account.report.rows.filter(other);
      account.history = account.history.filter(other);
      account.filing.rules = account.filing.rules.filter(other);
    }
    return view;
  });
  const inBoth = (action, title, address) => `${action}: ${title}, ${address}, ${own}`;
  await edited.getByText("Other options").click();
  await button(inBoth("Forget the rule", "Kitchen club", "team@home.example.test"), edited).click();
  await list("Kitchen club").waitFor({ state: "detached" });
  await focused(page.getByRole("region", { name: "Mailing lists", exact: true }), "the focus stays on the page when the list is gone");
  await real();
  check("an edited rule shows its differences, and the user can forget it");

  // Another folder, then new mail and where it is.
  const garden = rule("Garden news", "active");
  await garden.getByText("Other options").click();
  await button(/^Change the folder: /, garden).click();
  await select(inOwn, "Newsletters");
  await button("Check and approve", bar).click();
  await review.getByText(/^Until now the rule files it in Garden\/News\./).waitFor();
  await approve();
  await garden.getByText("New mail from Garden news goes to Newsletters and stays unread, if any still arrives here.").waitFor();
  await navigate("Overview");
  await page.getByRole("combobox", { name: "Select account", exact: true }).click();
  await page.getByRole("option", { name: /mailbox\.org/ }).click();
  const scanned = page.waitForResponse((r) => r.url().endsWith("/accounts/scan"));
  await button("Scan mailbox").first().click();
  await scanned;
  await page
    .getByText("Scan complete", { exact: true })
    .filter({ visible: true })
    .first()
    .waitFor({ timeout: 60000 });
  await navigate("Subscriptions");
  await garden.getByText("Mail since the rule started").click();
  await garden.getByRole("definition").filter({ hasText: /^1 message, 1 unread$/ }).waitFor();
  await button(/^Show mail in Newsletters: /, garden).click();
  await garden.getByText(/^1 message of this list to alias@home\.example\.test\./).waitFor();
  assert.equal(await garden.getByRole("table").getByRole("row").count(), 2);
  await shot("arrivals", garden);
  check("the folder of a rule can change, and the page shows where its mail is and what is unread");

  // Stopping says which rule takes over.
  const books = rule("Book corner", "active");
  await books.getByText("Other options").click();
  // One account can get the list at two addresses, so the label names the address.
  await button(inBoth("Stop filing", "Book corner", "team@home.example.test"), books).click();
  await review.getByText(/^Mailroom removes the rule in .* that files mail from Book corner/).waitFor();
  await review.getByText("Table and single actions").click();
  await review.getByRole("cell", { name: "Books, by your rule “Reading”" }).waitFor();
  await approve();
  await books.waitFor({ state: "detached" });
  check("stopping a rule shows where the next message goes and removes the rule");

  // An offer to make an exception goes with the choice it was about, and takes the
  // choices as they are when the user accepts it.
  const offer = button(/^Make an exception for Book corner/);
  await choose("Book corner");
  await radio(place("Book corner", own), "File it").check();
  await button("Check and approve", bar).click();
  await offer.waitFor();
  await select(place("Book corner", own), "Another new folder…");
  await place("Book corner", own).getByRole("textbox", { name: "Name of the new folder" }).fill("Reading list");
  assert.equal(await offer.count(), 0, "a new folder drops the offer for the old one");
  assert.equal((await page.getByRole("alert").allInnerTexts()).join(""), "", "no other error stays behind the offer");
  await button("Check and approve", bar).click();
  await offer.waitFor();
  await choose("Kitchen club");
  await radio(place("Kitchen club", own), "File it").check();
  const asked = page.waitForRequest((r) => r.url().endsWith("subscription-review") && r.postDataJSON().command.action === "preview");
  await offer.click();
  const { selections } = (await asked).postDataJSON().command.input;
  assert.deepEqual(
    selections.map(({ filing }) => [filing.destination, filing.exception ?? false]).sort(),
    [["Newsletters", false], ["Reading list", true]],
    "the exception covers the current choices",
  );
  await button("Back to Subscriptions", review).click();
  await undo("Kitchen club");
  await choose("Book corner");
  await undo("Book corner");
  check("an exception follows the current choices, and a changed choice drops the offer");

  // One account of the list is refused, so the approval covers only the other.
  await choose("Garden news");
  await radio(inOwn, "Change the folder").check();
  await radio(inGmail, "File it").check();
  await button("Check and approve", bar).click();
  await review.getByText(/The rule already files mail from Garden news in Newsletters\./).waitFor();
  await approve();
  await bar.getByText("1 choice ready to check").waitFor();
  await button(/^Choose for Garden news/).click();
  assert.ok(await radio(inOwn, "Change the folder").isChecked(), "the refused account keeps its choice");
  assert.ok(await radio(inGmail, "Leave as is").isChecked(), "the approved account is done");
  await undo("Garden news");
  // This rule was only ever saved here, so nothing says that one was removed.
  await more(guided, "Stop filing");
  await button(/^Approve \d+ actions?$/, review).click();
  await batch.getByText(/Stop filing · No rule from Mailroom is left$/).waitFor();
  await button("Close", batch).click();
  await guided.waitFor({ state: "detached" });
  check("an approval keeps the choices it left out, and a discarded choice is no removed rule");

  // States that the made-up mailbox does not reach by itself.
  const at = Math.floor(Date.now() / 1000);
  const shown = async (change, view = () => {}) => {
    await page.unrouteAll({ behavior: "wait" });
    await answer("open", (seen) => {
      for (const { filing } of seen.accounts)
        for (const row of filing.rules)
          if (row.sender.endsWith("@garden.example") && row.manager === "mailroom")
            change(row, filing);
      view(seen);
      return seen;
    });
  };
  const waiting = { needs_attention: true };
  const states = [
    ["saved", "Your choice for Garden news is saved, but no rule runs yet.", "Set up the rule",
      (r) => Object.assign(r, { status: "saved", installed: null, arrivals: null, needs_attention: false })],
    ["active", "Mailroom does not know whether the rule for Garden news still runs.", "Check again",
      (r) => { r.installed.check_failed_at = at; r.needs_attention = true; }],
    ["change_pending", "The rule for Garden news still names the folder Newsletters.", "Change it now",
      (r) => Object.assign(r, waiting, { status: "change_pending", destination: "Garden" })],
    ["stop_pending", "The rule for Garden news still runs.", "Stop it now",
      (r) => Object.assign(r, waiting, { status: "stop_pending", destination: null })],
    ["missing", "The rule for Garden news is gone at mailbox.org.", "Set the rule up again",
      (r) => { Object.assign(r, waiting, { status: "missing" }); r.installed.found = { state: "missing" }; }],
    ["destination_missing", "The folder Newsletters for Garden news is gone.", "Create the folder again",
      (r) => Object.assign(r, waiting, { status: "destination_missing" })],
  ];
  // The rule never started, but nobody knows about its folder.
  const noFolder = (r) => {
    states[0][3](r);
    r.activity[0].folder = { at, name: "Garden", outcome: "no_answer" };
  };
  for (const [status, title, action, change] of states) {
    await shown(change);
    await reload();
    const block = rule("Garden news", status);
    await block.getByText(title, { exact: true }).waitFor();
    await button(new RegExp(`^${action}: `), block).waitFor();
  }
  check("the page says when a rule waits, is gone, lost its folder or could not be checked");

  await shown(noFolder);
  await reload();
  await rule("Garden news", "saved").getByText(/^No clear answer came back about the new folder Garden\./).waitFor();
  await more(rule("Garden news", "saved"), "Check again");
  await reload();
  await rule("Garden news", "saved").getByText("Changes to this rule").click();
  await rule("Garden news", "saved").getByText(/ · No clear answer about the new folder Garden$/).waitFor();
  check("a folder without an answer has its own line and can be checked");

  // Without a good check or access, no text says what the rule does now.
  const unanswered = ["outcome_unknown", , , (r) => Object.assign(r, waiting, { status: "outcome_unknown", unanswered_since: at })];
  const lost = {
    "failed check": (r) => { r.installed.check_failed_at = at; },
    "expired access": (r, filing) => {
      r.needs_attention = true;
      filing.access = { mode: "mailroom", rules_current: false, live_writes: true };
      filing.access_ended = true;
    },
  };
  for (const [cause, lose] of Object.entries(lost))
    for (const [status, , , change] of [...states.slice(1), unanswered]) {
      await shown((r, filing) => { change(r, filing); lose(r, filing); });
      await reload();
      const block = rule("Garden news", status);
      await block.getByText(/At the last good check /).waitFor();
      const text = await block.innerText();
      const claim = /The rule for Garden news still|goes to|still names it|gone at mailbox\.org/;
      if (status !== "missing" || !/^At the last good check it was gone/m.test(text))
        assert.doesNotMatch(text, claim, `${status} after ${cause}`);
      if (cause === "expired access") await button(/^Open setting: /, block).waitFor();
      if (status === "change_pending") await shot(cause.replace(" ", "-"), block);
      if (status === "missing" || status === "destination_missing") continue;
      await button(/^Choose for Garden news/).click();
      await now.getByRole("cell", { name: "Unclear, at the last good check: Newsletters", exact: true }).waitFor();
      await button(/^Close Garden news/).click();
    }
  check("after a failed check or expired access the page only names what the last good check saw");

  // Once a check proves that the address left the account, no rule can file its mail.
  const reaching = (accounts) => (view) => {
    const { account, filing } = view.accounts.find((a) => a.filing.rules.some((r) => r.sender.endsWith("@garden.example")));
    const { list_key } = filing.rules.find((r) => r.sender.endsWith("@garden.example"));
    const others = view.accounts.filter((a) => a.account !== account);
    const found = { everyone: view.accounts, others }[accounts];
    if (found)
      view.reaches[list_key] = { accounts: found.map((a) => ({ account: a.account, login: a.account === account ? own : gmail })), other_mailboxes: [] };
    else delete view.reaches[list_key];
  };
  const arrives = now.getByRole("row").filter({ hasText: own });
  const running = ["active", "The rule for Garden news runs, but has nothing to file.", , () => {}];
  const filter = ["set_up_unverified", , , (r) => Object.assign(r, { status: "set_up_unverified", manager: "user", installed: null, arrivals: null, recorded: { at, destination: "Newsletters" } })];
  for (const [status, title, , change] of [running, ...states, unanswered, filter]) {
    await shown(change, reaching("others"));
    await reload();
    const block = rule("Garden news", status);
    await block.getByText(`Mail from Garden news to alias@home.example.test no longer arrives in ${own}.`, { exact: true }).waitFor();
    if (status === "active" && title === running[1]) await block.getByText(title, { exact: true }).waitFor();
    assert.doesNotMatch(await block.innerText(), /[Nn]ew mail (from .* )?(goes|should go)|still files in|where new mail goes/, `${status} for an account without the mail`);
    await choose("Garden news");
    if (status === "active") await radio(inOwn, "Change the folder").check();
    await arrives.getByRole("cell", { name: "No longer arrives here", exact: true }).waitFor();
    await arrives.getByRole("cell", { name: "No change", exact: true }).waitFor();
    if (title === running[1]) await shot("gone", list("Garden news"));
    await undo("Garden news");
  }
  await shown(running[3], reaching("others"));
  await reload();
  await more(rule("Garden news", "active"), "Stop filing");
  await review.getByText("Table and single actions").click();
  const planned = review.getByRole("row").filter({ hasText: own });
  await planned.getByRole("cell", { name: "No longer arrives here", exact: true }).waitFor();
  await planned.getByRole("cell", { name: "No change", exact: true }).waitFor();
  await button("Back to Subscriptions", review).click();
  await choose("Garden news");
  await radio(inOwn, "Change the folder").check();
  await select(inOwn, "Another new folder…");
  await name.fill("Garden/Later");
  await button("Check and approve", bar).click();
  await review.getByText("That mail no longer arrives there, so there is nothing to file for now.", { exact: true }).waitFor();
  assert.equal(await review.getByText(/^Until now the rule files /).count(), 0);
  await button("Back to Subscriptions", review).click();
  // Without a current check the rule counts, for mail that may still arrive.
  await shown(running[3], reaching("nobody knows"));
  await reload();
  await arrives.getByRole("cell", { name: "If it still arrives here: Newsletters, unread", exact: true }).waitFor();
  await arrives.getByRole("cell", { name: "If it still arrives here: Garden/Later, unread", exact: true }).waitFor();
  await undo("Garden news");
  // A rule outlives the mail of its list, and its address still tells whether the mail
  // can go elsewhere.
  const ruleOnly = (view) => {
    reaching("nobody knows")(view);
    const { account, filing } = view.accounts.find((a) => a.filing.rules.some((r) => r.sender.endsWith("@garden.example")));
    const { list_key } = filing.rules.find((r) => r.sender.endsWith("@garden.example"));
    const others = (r) => r.list_key !== list_key;
    for (const seen of view.accounts) {
      seen.report.rows = seen.report.rows.filter(others);
      seen.history = seen.history.filter(others);
      if (seen.account !== account) seen.filing.rules = seen.filing.rules.filter(others);
    }
  };
  for (const [recipient, says] of [
    ["alias@home.example.test", /^New mail from news@garden\.example .*goes to Newsletters and stays unread, if any still arrives here\.$/],
    [own, /^New mail from news@garden\.example .*goes to Newsletters and stays unread\.$/],
  ]) {
    await shown((r) => Object.assign(r, { recipient }), ruleOnly);
    await reload();
    await page.getByText(says).waitFor();
  }
  check("a rule promises nothing for an account that no longer gets the mail");

  // The status, the review and both columns of the table word one answer. Each promise
  // names the doubt about arriving mail and the user's rule that acts first, and the
  // status promises nothing that the table calls unclear.
  const promises = (text) => /goes to|still files in|where new mail goes|(Newsletters|Garden\/Later), (unread|if your)|As your other rules say/.test(text);
  const agree = (texts, { doubt, first }, about) => {
    for (const [where, text] of Object.entries(texts)) {
      if (!promises(text)) continue;
      assert.equal(/still arrives (here|there)/.test(text), doubt, `${where} about arriving mail, ${about}: ${text}`);
      assert.equal(/Reading/.test(text), first, `${where} about the rule that acts first, ${about}: ${text}`);
    }
  };
  const cell = (row, column) => row.getByRole("cell").nth(column).innerText();
  const acts = (r) => { if (r.installed) r.installed.may_act_first = ["Reading"]; };
  const changed = ["edited", , , (r) => { Object.assign(r, waiting, { status: "edited" }); r.installed.found = { state: "edited", text: "" }; }];
  const leaving = ["needs_removal", , , (r) => { filter[3](r); Object.assign(r, { status: "needs_removal", destination: null }); }];
  const left = ["removed_unverified", , , (r) => { filter[3](r); Object.assign(r, { status: "removed_unverified", destination: null, recorded: { at, destination: null } }); }];
  const owns = ["active", "change_pending", "stop_pending"];
  for (const known of ["everyone", "nobody knows"])
    for (const [status, , , change] of [running, ...states, unanswered, changed, filter, leaving, left]) {
      const about = `${status}, ${known}`;
      const doubt = known === "nobody knows";
      await shown((r) => { change(r); acts(r); }, reaching(known));
      await reload();
      const said = (await rule("Garden news", status).innerText()).split("\nOther options")[0];
      await openCard(/^Choose for Garden news/);
      const table = await cell(arrives, 0);
      const unseen = status === "active" && change !== running[3];
      const first = owns.includes(status) && !unseen;
      agree({ status: said, table }, { doubt, first }, about);
      if (/^Unclear/.test(table)) assert.ok(!promises(said), `the status promises what the table calls unclear, ${about}: ${said}`);
      if (status === "edited") assert.equal(table, "Unclear, the rule changed at your provider");
      if (first) assert.ok(promises(table), `the table names the folder, ${about}`);
    }
  for (const known of ["everyone", "nobody knows"]) {
    await shown((r) => { running[3](r); acts(r); }, reaching(known));
    await answer("preview", (plan) => {
      for (const { actions } of plan.previews)
        for (const { filing } of actions) if (filing) filing.may_act_first = ["Reading"];
      return plan;
    });
    await reload();
    await choose("Garden news");
    await radio(inOwn, "Change the folder").check();
    await select(inOwn, "Another new folder…");
    await name.fill("Garden/Later");
    const limits = { doubt: known === "nobody knows", first: true };
    const chosen = await cell(arrives, 1);
    await button("Check and approve", bar).click();
    await review.getByText("Table and single actions").click();
    const inReview = review.getByRole("row").filter({ hasText: own });
    const texts = { card: chosen, now: await cell(inReview, 0), after: await cell(inReview, 1) };
    for (const [where, text] of Object.entries(texts)) assert.ok(promises(text), `${where} names a folder: ${text}`);
    agree(texts, limits, known);
    const planned = await review.getByText(/^Mailroom files new mail from Garden news/).innerText();
    assert.equal(/if any still arrives there/.test(planned), limits.doubt, planned);
    await review.getByText(/^These rules run first .*: Reading\.$/).waitFor();
    if (limits.doubt) await shot("limits", review);
    await button("Back to Subscriptions", review).click();
    await undo("Garden news");
  }
  check("the status, the review and the table promise the same, with the same limits");

  // A stop that has nothing to remove any more only forgets the choice.
  await shown(running[3]);
  await answer("preview", (plan) => {
    for (const { actions } of plan.previews)
      for (const { filing } of actions) Object.assign(filing, { step: "discard", installed: null });
    return plan;
  });
  await reload();
  await more(rule("Garden news", "active"), "Stop filing");
  await review.getByText(`Mailroom forgets your saved choice for Garden news in ${own}. Nothing changes at mailbox.org.`, { exact: true }).waitFor();
  await review.getByText("Table and single actions").click();
  await review.getByText("Mailroom forgets the choice on this Mac and changes nothing at your provider.", { exact: true }).waitFor();
  const discarded = review.getByRole("row").filter({ hasText: own });
  assert.deepEqual([await cell(discarded, 0), await cell(discarded, 1)], ["If it still arrives here: As your other rules say", "No change"]);
  await button("Back to Subscriptions", review).click();
  check("stopping a rule that is already gone says that Mailroom only forgets the choice");

  // Mailroom changes a rule only with access and after it has read the current rules.
  const unread = (r, filing) => { filing.access = { mode: "mailroom", rules_current: false, live_writes: true }; };
  for (const [cause, lose] of [["expired access", lost["expired access"]], ["unread rules", unread]]) {
    await shown((r, filing) => { states[2][3](r); lose(r, filing); });
    await reload();
    assert.equal(await button(/^Change it now: /).count(), 0, `no change with ${cause}`);
    for (const option of ["Change the folder", "Stop filing"]) {
      await choose("Garden news");
      await radio(inOwn, option).check();
      assert.equal(await cell(arrives, 1), "No change", `${option} with ${cause}`);
      await undo("Garden news");
    }
    await choose("Book corner");
    await radio(place("Book corner", own), "File it").check();
    const booked = list("Book corner").getByRole("table", { name: "Where the next message goes" }).getByRole("row").filter({ hasText: own });
    assert.equal(await cell(booked, 1), "No change", `a new rule with ${cause}`);
    await undo("Book corner");
  }
  check("the table predicts no change that the server refuses or only saves");

  // The way back to a refused sign-in stays, also while Mailroom may write rules.
  await shown(lost["expired access"]);
  await page.route("**/api/accounts/subscription-setup", async (intercepted) => {
    const response = await intercepted.fetch();
    const answered = await response.json();
    answered.setup.needs.filing.state = "expired";
    return intercepted.fulfill({ response, json: answered });
  });
  await reload();
  await choose("Book corner");
  await radio(place("Book corner", own), "File it").check();
  await button(/^Open setting: .*Book corner, owner@/, place("Book corner", own)).waitFor();
  await shot("expired", place("Book corner", own));
  await undo("Book corner");
  check("an account with expired access links to its setting");

  // Two filters for one list can differ in the address and the folder alone.
  await page.unrouteAll({ behavior: "wait" });
  await answer("open", (view) => {
    const row = view.accounts.flatMap((a) => a.filing.rules).find((r) => r.sender.endsWith("@garden.example"));
    Object.assign(row, waiting, {
      manager: "user", status: "needs_setup", installed: null, arrivals: null, destination: "Newsletters",
      recorded: { at, destination: "Old news" },
      guide: {
        provider: "mailbox_org", query: null, list_id: "news.garden.example", recipient: "alias@home.example.test",
        destination: "Newsletters", previous_destination: "Old news",
        steps: ["open_filter_settings", "find_filter", "change_destination", "save_filter"],
      },
    });
    return view;
  });
  await reload();
  const find = rule("Garden news", "needs_setup").getByRole("listitem").filter({ hasText: "Find the filter" });
  for (const value of ["news.garden.example", "alias@home.example.test", "Old news"])
    await find.getByText(value, { exact: true }).waitFor();
  await shot("find", rule("Garden news", "needs_setup"));
  check("the steps name both conditions and the folder of the filter to change");

  // A rule change that waits after its approval ended gets a new review.
  await shown(
    () => {},
    (view) => {
      const garden = (r) => r.sender.endsWith("@garden.example") && r.manager === "mailroom";
      const { account, filing: { rules } } = view.accounts.find((a) => a.filing.rules.some(garden));
      const { subscription } = rules.find(garden);
      const files = (a) => a.account === account && a.filing?.method === "file";
      const seen = view.batches.find((b) => b.actions.some(files));
      const action = seen.actions.find(files);
      const filing = { method: "file", destination: "Garden/News" };
      const open = { ...action, subscription, filing, state: "waiting", open: true, can_continue: false };
      view.batches.push({ ...seen, id: "waits", approval_ends_at: at - 60, actions: [open] });
    },
  );
  await reload();
  await button("Check 1 and continue", batch).click();
  await review.getByText(/ under Garden\/News and leaves it unread, if any still arrives there\.$/).waitFor();
  await button("Back to Subscriptions", review).click();
  check("a rule change that waits after its approval ended is checked again");

  // A real account only saves the choice until the screens have been tried.
  await shown(
    () => {},
    (view) => {
      view.synthetic = false;
      view.requests_refused = "trial_pending";
      for (const { filing } of view.accounts)
        if (filing.access.mode === "made_up")
          filing.access = { mode: "mailroom", rules_current: false, live_writes: false };
    },
  );
  await reload();
  await page.getByText(/^Mailroom sends no real request and changes no real rule yet\./).waitFor();
  await choose("Book corner");
  await radio(place("Book corner", own), "File it").check();
  await place("Book corner", own).getByText("For now Mailroom only saves your choice. Nothing changes at mailbox.org.").waitFor();
  await button(`Check the rules in ${own}`).waitFor();
  assert.equal(await button(/^Set up the rule: /).count(), 0, "no action that the server refuses");
  await list("Book corner").getByRole("button", { name: "Undo this choice" }).click();
  check("a real account says that Mailroom only saves the choice for now");

  // Every obstacle says why, and only another rule of the user allows an exception.
  await real();
  const obstacles = [
    [{ code: "list_unknown" }, "These messages do not name one list"],
    [{ code: "relayed" }, "Mailroom cannot file mail that your alias service forwards"],
    [{ code: "recipient_unknown" }, "Mailroom cannot tell for sure which of your addresses"],
    [{ code: "receipts", count: 2 }, "2 messages from Book corner look like receipts."],
    [{ code: "destination_invalid" }, "Mailroom cannot file mail there."],
    [{ code: "destination_missing" }, "The folder Newsletters no longer exists."],
    [{ code: "already_active" }, "The rule already files mail from Book corner"],
    [{ code: "rules_unchecked" }, "Mailroom does not know your current rules."],
    [{ code: "no_active_rules" }, "Your provider runs no rule script"],
    [{ code: "rules_unsupported" }, "Your provider's rules cannot check how many addresses"],
    [{ code: "edited" }, "The rule for Book corner changed at your provider"],
    [{ code: "outcome_unknown" }, "The last change to the rule for Book corner got no answer."],
    [{ code: "nothing_to_stop" }, "There is no rule for Book corner left to stop."],
    [{ code: "exception_blocked" }, "One of your rules stands before Mailroom's rules"],
    [{ code: "already_filed", rule: "Reading" }, "Your rule “Reading” already files this mail"],
    [{ code: "rule_behind", rules: ["Reading", "Bills"] }, "that your own rules behind Mailroom's are for: “Reading” and “Bills”."],
    [{ code: "unverifiable", rule: "Reading" }, "Mailroom cannot tell for sure what your rule “Reading” does"],
  ];
  await list("Book corner").getByRole("radio", { name: /^File it or keep it/ }).check();
  await radio(place("Book corner", own), "File it").check();
  await answer("preview", (plan) => {
    const [first] = plan.set_aside;
    plan.set_aside = obstacles.map(([obstacle]) => ({ ...first, obstacle }));
    return plan;
  });
  await button("Check and approve", bar).click();
  for (const [, text] of obstacles) await page.getByText(text).first().waitFor();
  assert.equal(await button(/^Make an exception/).count(), 0);
  await page.unrouteAll({ behavior: "wait" });
  check("every reason why a list cannot be filed has its own sentence");

  // The widest states fit a small screen in German.
  await language("Deutsch");
  const size = page.viewportSize();
  const unseen = ["change_pending", , , (r) => { states[2][3](r); lost["failed check"](r); }];
  for (const [status, , , change] of [...states, unseen]) {
    await shown(change);
    await reload("Aktualisieren");
    await rule("Garden news", status).waitFor();
    for (const width of [320, 390]) {
      await page.setViewportSize({ width, height: 900 });
      await noOverflow(`German ${status} rule at ${width}`);
    }
    if (status === "missing") await shot("de-320", list("Garden news"));
    await page.setViewportSize(size);
  }
  await shown((r) => { r.installed.may_act_first = ["Reading"]; }, reaching("nobody knows"));
  await reload("Aktualisieren");
  await rule("Garden news", "active").getByText("Neue Mails von Garden news landen unter Newsletters und bleiben ungelesen, falls hier noch welche ankommen.", { exact: true }).waitFor();
  await rule("Garden news", "active").getByText("Diese Regeln laufen vorher und können einzelne Mails anders behandeln: Reading.", { exact: true }).waitFor();
  await openCard(/^Für Garden news.* wählen$/);
  await list("Garden news").getByRole("cell", { name: "Falls hier noch Mails ankommen: Newsletters, ungelesen, außer eine deiner Regeln greift vorher: Reading", exact: true }).waitFor();
  await page.unrouteAll({ behavior: "wait" });
  await language("English");
  await reload();
  check("the rules fit small screens in German");
}

// Run in the claimant tab after the Gate rehearsal has checked a replay.
async (page) => {
  const ref = await page.evaluate(() => JSON.parse(window.bwgRehearsal.maybeRedemptionBody).action_reference);
  if (!/^action_[0-9a-f]{32}$/.test(ref)) throw new Error("invalid action");
  await page.goto(page.url().split("/reference/")[0] + "/signup?actionReference=" + ref);
  const email = page.locator('input[type="email"]');
  await email.waitFor({timeout:10000});
  await email.fill("regtest@example.invalid");
  await page.getByRole("button",{name:"Send verification code"}).click();
  await page.locator('[autocomplete="one-time-code"]').waitFor({timeout:5000});
  return "signup: queued";
}

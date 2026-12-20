import {Database} from "bun:sqlite";

// Read only the isolated test inbox. The generated code never enters a CLI argument or log.
const db = new Database(Bun.argv[2]!, { readonly: true });
const rows = db.query("SELECT body FROM outbox WHERE recipient='regtest@example.invalid'").all() as {body:string}[];
const maybeCode = rows[0]?.body.match(/\b\d{8}\b/u)?.[0];
if (rows.length !== 1 || !maybeCode) throw new Error("Expected one signup message");
await Bun.write(Bun.argv[3]!, `async (page) => {
  await page.locator('[autocomplete="one-time-code"]').fill("${maybeCode}");
  await page.getByRole("button", {name: "Verify email"}).click();
  await page.getByRole("heading", {name:"Save a passkey"}).waitFor({timeout:5000});
  return "signup: verified";
}`);
db.close();

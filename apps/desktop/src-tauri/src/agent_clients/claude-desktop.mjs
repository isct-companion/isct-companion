// Claude Desktop starts local servers as programs that talk over stdin and
// stdout; IsctCompanion's server answers over HTTP on this computer. This
// passes each message on. The server keeps no session and answers every
// request with one JSON body, so nothing here has to stream or reconnect.
import { readFile } from "node:fs/promises";
import { createInterface } from "node:readline";

const { ISCT_MCP_URL: url, ISCT_MCP_TOKEN_FILE: tokenFile } = process.env;
let protocol;

async function post(line) {
  // Read every time: the app makes the token when access is first allowed.
  const token = (await readFile(tokenFile, "utf8")).trim();
  const response = await fetch(url, {
    method: "POST",
    headers: {
      Authorization: `Bearer ${token}`,
      "Content-Type": "application/json",
      Accept: "application/json, text/event-stream",
      ...(protocol && { "MCP-Protocol-Version": protocol }),
    },
    body: line,
  });
  const body = await response.text();
  if (!response.ok) throw new Error(`${response.status} ${body}`);
  return body;
}

createInterface({ input: process.stdin }).on("line", async (line) => {
  if (!line.trim()) return;
  let message;
  try {
    message = JSON.parse(line);
  } catch {
    return;
  }
  try {
    const body = await post(line);
    if (message.id === undefined || !body.trim()) return;
    const answer = JSON.parse(body);
    if (message.method === "initialize")
      protocol = answer.result?.protocolVersion;
    process.stdout.write(`${JSON.stringify(answer)}\n`);
  } catch (error) {
    console.error(error);
    if (message.id === undefined) return;
    const failure = {
      jsonrpc: "2.0",
      id: message.id,
      error: {
        code: -32000,
        message:
          "IsctCompanion did not answer. Open it and, in Settings > AI assistants, let assistants on this computer connect.",
      },
    };
    process.stdout.write(`${JSON.stringify(failure)}\n`);
  }
});

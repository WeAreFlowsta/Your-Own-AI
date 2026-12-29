// Another program holds the ports the app's engines usually take (a
// developer's own web server on 8080, a proxy in a container): the app
// leaves that program alone, moves its own server to a free port for the
// session, and the chat still answers. Before 0.9.1 it ended whatever
// listened on 8080 and, when it could not, sent every prompt there.
import net from "node:net";
import { ask, invoke, lastReply, shot, waitForChat, waitForReplyDone } from "./_helpers";

const OFFSET = Number(process.env.YOAI_PORT_OFFSET ?? 0) || 0;
const PORTS = { chat: 8080 + OFFSET, embed: 8091 + OFFSET, util: 8092 + OFFSET };

/** A listener of our own on `port`, standing in for someone else's server:
 *  it accepts connections, says nothing a model server would, and keeps the
 *  request line of each thing it was asked. */
async function hold(port: number): Promise<{ server: net.Server; asked: () => string[] }> {
  const asked: string[] = [];
  for (let i = 0; i < 40; i++) {
    const server = net.createServer((socket) => {
      const at = asked.push("(nothing sent)") - 1;
      socket.on("error", () => undefined);
      socket.once("data", (d) => {
        asked[at] = d.toString("latin1").split("\r\n")[0].slice(0, 80);
        socket.end("HTTP/1.1 418 I'm a teapot\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
      });
      setTimeout(() => socket.destroy(), 5_000).unref();
    });
    const ok = await new Promise<boolean>((done) => {
      server.once("error", () => done(false));
      server.listen(port, "127.0.0.1", () => done(true));
    });
    if (ok) return { server, asked: () => asked };
    await new Promise((r) => setTimeout(r, 500));
  }
  throw new Error(`port ${port} never came free for the test's own listener`);
}
/** Whether something answers on `port`. */
const listening = (port: number) =>
  new Promise<boolean>((done) => {
    const s = net.connect(port, "127.0.0.1");
    s.once("connect", () => { s.destroy(); done(true); });
    s.once("error", () => done(false));
    setTimeout(() => { s.destroy(); done(false); }, 3_000).unref();
  });

describe("another program holds the engines' usual ports", () => {
  const held: { name: string; port: number; server: net.Server; asked: () => string[] }[] = [];
  after(async () => {
    await Promise.all(held.map((h) => new Promise((r) => h.server.close(() => r(undefined)))));
    // Back on their usual ports for the specs that follow.
    for (const stop of ["stop_llama_server", "stop_embedding_server", "stop_utility_server"]) await invoke(stop).catch(() => undefined);
  });

  it("leaves that program running, moves its own servers, and still answers", async function () {
    this.timeout(900_000);
    await waitForChat();
    // The app's own servers stop, and "someone else" takes their ports.
    for (const stop of ["stop_llama_server", "stop_embedding_server", "stop_utility_server"]) await invoke(stop).catch(() => undefined);
    // A port some other program on this machine really holds (the app's own
    // servers are stopped, and it still answers) is the case itself: it is
    // left to that program, and checked afterwards to be running still.
    const theirs: { name: string; port: number }[] = [];
    for (const [name, port] of Object.entries(PORTS)) {
      try {
        held.push({ name, port, ...(await hold(port)) });
      } catch (e) {
        if (!(await listening(port))) throw e;
        theirs.push({ name, port });
        console.log(`e2e: the ${name} port ${port} is held by another program on this machine: left to it`);
      }
    }
    console.log(`e2e: the test holds ${held.map((h) => `${h.name} ${h.port}`).join(", ")}`);

    await ask("Ports test: name one color and nothing else.");
    await waitForReplyDone(600_000);
    const reply = ((await lastReply())?.text ?? "").trim();
    console.log(`e2e: with the usual ports held the reply was: ${reply.slice(0, 120)}`);
    expect(reply.length).toBeGreaterThan(0);
    expect(reply).not.toContain("empty reply");
    await shot("ports-taken-reply");

    // Nobody's server was ended, and no prompt was sent to it.
    for (const h of held) expect(h.server.listening).toBe(true);
    for (const t of theirs) expect(await listening(t.port)).toBe(true);
    // What it was asked is the app's "is my server up?" (GET /health, while
    // the app had no server of its own yet), never a prompt or anything else.
    for (const h of held) {
      const asked = h.asked();
      const kinds = [...new Set(asked)];
      console.log(`e2e: the stand-in on the ${h.name} port was asked ${asked.length} time(s): ${JSON.stringify(kinds)}`);
      expect(kinds.filter((k) => !/^GET \/health HTTP\/1\.1$/.test(k) && k !== "(nothing sent)")).toEqual([]);
    }
  });
});

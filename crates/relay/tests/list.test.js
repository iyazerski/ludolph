import { expect, test } from "bun:test";
import { mountPhone } from "./harness.js";

for (const slow of ["hangs", "fails"]) {
  test(`a Mac that ${slow} doesn't hide the other Mac`, async () => {
    const online = { online: true, version: "1" };
    const phone = await mountPhone({
      setup: ({ window }) => window.localStorage.setItem("piron.mac", "vpn"),
      fetch: async (path, options, { reply }) => {
        if (path === "/api/machines") {
          return Response.json({ machines: [{ id: "vpn", name: "Work", status: online }, { id: "home", name: "Home", status: online }] });
        }
        if (path === "/api/call/vpn") {
          return slow === "hangs" ? new Promise(() => {}) : Response.json({ error: "this Mac didn't answer in time" }, { status: 400 });
        }
        expect(path).toBe("/api/call/home");
        const { data } = JSON.parse(options.body);
        const chats = [{ id: "chat", title: "Build a clock", status: "idle", lastMessageAt: "2026-01-01T00:00:00Z" }];
        return reply(data, { ok: { chats } });
      },
    });
    try {
      phone.run("links.set('vpn', link); links.set('home', link); route()");
      const settle = () => new Promise(resolve => phone.window.setTimeout(resolve, 20));
      await settle();
      const tabs = [...phone.document.querySelectorAll(".mac-tab")];
      expect(tabs.map(t => t.textContent)).toEqual(["Work", "Home"]);
      const note = phone.document.querySelector(".offline-note")?.textContent;
      expect(note).toBe(slow === "fails" ? "Work isn't answering. Retrying…" : undefined);

      tabs[1].click();
      await settle();
      expect(phone.document.querySelector(".row .title")?.textContent).toBe("Build a clock");
    } finally {
      await phone.close();
    }
  });
}

test("a notice settles its chat in the list before the next poll", async () => {
  let worker;
  let lists = 0;
  const phone = await mountPhone({
    setup: ({ window, context }) => {
      worker = new window.EventTarget();
      worker.register = () => Promise.resolve();
      context.navigator = { serviceWorker: worker };
    },
    fetch: async (path, options, { openCall, reply }) => {
      if (path === "/api/machines") return Response.json({ machines: [{ id: "mac", name: "Mac", status: { online: true } }] });
      const { data, request } = await openCall(options);
      expect(request.tool).toBe("list_chats");
      // Later polls never answer, so only the notice can change the row.
      if (lists++) return new Promise(() => {});
      const chats = [{ id: "chat", title: "Build a clock", status: "working", lastMessageAt: "2026-01-01T00:00:00Z" }];
      return reply(data, { ok: { chats } });
    },
  });
  try {
    phone.run("links.set('mac', link); route()");
    const corner = async () => {
      await new Promise(resolve => phone.window.setTimeout(resolve, 20));
      return phone.document.querySelector(".row .corner")?.textContent;
    };
    expect(await corner()).toBe("Working");

    const notice = { kind: "finished", machine: "mac", chat: "chat", title: "Build a clock", body: "Done" };
    worker.dispatchEvent(new phone.window.MessageEvent("message", { data: { type: "notice", notice, shown: true } }));

    expect(await corner()).not.toBe("Working");
    expect(lists).toBe(2);
    expect(phone.document.querySelector(".toast")).toBeNull();
  } finally {
    await phone.close();
  }
});

test("beforeinstallprompt shows a one-tap install banner and hides once accepted", async () => {
  const phone = await mountPhone({
    fetch: async path => path === "/api/machines" ? Response.json({ machines: [] }) : new Promise(() => {}),
  });
  try {
    phone.run("route()");
    expect(phone.document.querySelector(".install-banner")?.classList.contains("hide")).toBe(true);

    let prompted = false;
    const event = new phone.window.Event("beforeinstallprompt", { cancelable: true });
    event.prompt = async () => { prompted = true; };
    event.userChoice = Promise.resolve({ outcome: "accepted" });
    phone.window.dispatchEvent(event);

    const banner = phone.document.querySelector(".install-banner");
    expect(event.defaultPrevented).toBe(true);
    expect(banner?.classList.contains("hide")).toBe(false);
    banner.querySelector(".btn").click();
    await new Promise(resolve => phone.window.setTimeout(resolve, 10));
    expect(prompted).toBe(true);
    expect(banner.classList.contains("hide")).toBe(true);
    expect(phone.window.localStorage.getItem("piron.installDismissed")).toBe("1");

    expect(phone.run("parsePairLink('https://relay.example/#/pair/abc/xyz')")).toEqual({ code: "abc", secret: "xyz" });
    expect(() => phone.run("parsePairLink('https://other.example/#/pair/abc/xyz')")).toThrow("other.example");
  } finally {
    await phone.close();
  }
});

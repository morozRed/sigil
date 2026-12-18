// The screenplay: every word on the desktop and the second at which everything happens.
// components/* draw it, scripts/story.ts plays it. All times are seconds from the start of the film.

export const REPO = "https://github.com/morozRed/sigil";
export const BETA = `${REPO}/releases`;
export const TAGLINE = "Write it down. Let it go.";

/** The sentence the person is writing when the first message lands, and how it ends once their head is clear. */
export const SENTENCE = ["The launch slipped because", " everyone was told and nobody wrote it down."];

export const CHAT = [
  { who: "Mara", hue: 338, time: "9:44 AM", text: "hey, do you remember that thing we have to do for Thursday?" },
  { who: "Jonas", hue: 158, time: "9:45 AM", text: "can you look into why exports keep timing out?", link: "LAUNCH-212" },
  { who: "Priya", hue: 32, time: "9:45 AM", text: "let’s check the pricing page next week" },
];
export const MAIL = [
  { who: "Helen Voss", time: "9:46 AM", subject: "Contract", text: "We’d need your answer by Friday, if possible. The board meets on Monday and I would like to bring them a yes." },
  { who: "Northwind Accounts", time: "9:38 AM", subject: "Invoice 1042", text: "This went to our old address. Could you resend it? We can’t release payment until it reaches the new one." },
  { who: "Tom Reyes", time: "9:47 AM", subject: "Re: Re: Re: Kickoff", text: "Let’s make it the 14th. Does that still work on your side?" },
];

/** What the person types into Sigil: one line per message above, in the same order. */
export const LINES = [
  { time: "09:51", text: "thursday agenda, mara is waiting", from: 25.3, to: 27.4 },
  { time: "09:51", text: "jonas: exports time out, LAUNCH-212", from: 27.9, to: 29.6 },
  { time: "09:52", text: "pricing page with priya, next week", from: 30.05, to: 31.35 },
  { time: "09:52", text: "helen needs a contract answer by friday", from: 31.85, to: 33.0 },
  { time: "09:52", text: "resend invoice 1042, northwind moved", from: 33.4, to: 34.4 },
  { time: "09:53", text: "atlas kickoff is the 14th, confirm", from: 34.8, to: 35.8 },
];

/** What Summary makes of those six lines that afternoon. `items` index into LINES. */
export const STREAMS = [
  { name: "Clients", gist: "Answer Helen first, then resend 1042", meta: "Fri", items: [3, 4, 5] },
  { name: "Team", gist: "Mara is waiting on your agenda", meta: "Thu", items: [0] },
  { name: "Product", gist: "Exports time out. Pricing is next week", meta: "you", items: [1, 2] },
];

/** The note that dies at its third line. `del` removes that many characters. */
export const NOTE = [
  { from: 14.95, to: 15.35, text: "To do\n" },
  { from: 15.6, to: 17.0, text: "1. thursday thing — mara\n" },
  { from: 17.25, to: 18.6, text: "2. export timeouts (jonas)\n" },
  { from: 18.85, to: 19.0, text: "3. " },
  { from: 20.1, to: 20.5, text: "pric" },
  { from: 21.0, to: 21.4, del: 4 },
];
export const DOC = [
  { from: 0.5, to: 2.7, text: SENTENCE[0] },
  { from: 38.2, to: 40.5, text: SENTENCE[1] },
];

export const AT = {
  jonasTyping: 5.2, jonas: 6.0, priyaTyping: 6.6, priya: 7.3,
  link: 8.5,          // click LAUNCH-212: the browser comes forward with one more tab
  mail: 10.4,         // click Helen's banner
  tom: 11.3,          // a third client lands while they read
  northwind: 12.3,    // click the invoice mail
  oldNote: 13.7,      // click a stale to-do window
  newNote: 14.5,      // ⌘N
  reread: 22.3,       // back to the chat to read it all again
  summon: 23.9,       // ⌘⇧Space
  dismiss: 36.6,      // Esc
  back: 37.7,         // click the document
  lapse: 40.9, lapseEnd: 43.4,   // the day goes by
  later: 43.8,        // ⌘⇧Space again
  expand: 46.6,       // click the Clients stream
  about: 48.2, live: 49.0,
};
export const END = 49.2;
/** Before 0 the desktop is empty, as the landing page shows it, and then the morning's windows open. */
export const START = -1.9;

/** Where ← and → jump to. */
export const BEATS = [0, 2.9, 9.2, 13.0, 19.3, AT.summon, AT.dismiss, AT.later, END];

/** Windows, back to front at the start. `open`/`close` are when each appears and goes. */
export const WINDOWS = [
  { id: "web", app: "Safari", open: -1.45, close: 42.3 },
  { id: "n1", app: "Notes", open: -1.1, close: 41.9 },
  { id: "n2", app: "Notes", open: -0.85, close: 41.7 },
  { id: "slack", app: "Slack", open: 4.5, close: 41.3 },
  { id: "mail", app: "Mail", open: AT.mail, close: 41.5 },
  { id: "notes", app: "Notes", open: AT.newNote, close: 41.1 },
  { id: "doc", app: "Pages", open: -0.45 },
] as const;
/** Each entry brings a window to the front. */
export const FOCUS = [
  { at: 4.5, id: "slack" }, { at: AT.link, id: "web" }, { at: AT.mail, id: "mail" }, { at: AT.oldNote, id: "n1" },
  { at: AT.newNote, id: "notes" }, { at: AT.reread, id: "slack" }, { at: AT.back, id: "doc" },
];

export const BANNERS = [
  { app: "Slack", from: 2.9, to: 4.5, title: "Mara", sub: "#launch", text: CHAT[0].text },
  { app: "Mail", from: 9.2, to: AT.mail, title: MAIL[0].who, sub: MAIL[0].subject, text: MAIL[0].text },
  { app: "Slack", from: 19.3, to: 24.6, title: "Mara", sub: "#launch", text: "did you see my message?" },
  { app: "Mail", from: 22.9, to: 25.0, title: "Northwind Accounts", sub: "Re: Invoice 1042", text: "Any update on this? Sorry to chase." },
];

/** Shortcuts the person presses, shown the way a screen recorder shows keystrokes. */
export const KEYS = [
  { at: AT.newNote, keys: ["⌘", "N"] },
  { at: AT.summon, keys: ["⌘", "⇧", "Space"] },
  ...LINES.map((l) => ({ at: l.to + 0.12, keys: ["↵"], brief: true })),
  { at: AT.dismiss, keys: ["esc"] },
  { at: AT.later, keys: ["⌘", "⇧", "Space"] },
];

/**
 * The pointer. It arrives at `to` (a selector, at fx/fy of its box) at `at`, having left `travel` seconds earlier.
 * `click` presses there, `shape` is what the pointer looks like while it rests, `hover` lights the target.
 */
export const CURSOR = [
  { at: 0, to: "#doc-sentence", fx: 0.62, fy: 2.4, travel: 0, shape: "text" },
  { at: 4.2, to: "#nc-0", fx: 0.42, fy: 0.55, travel: 0.85, click: 4.42, hover: true },
  { at: 5.5, to: "#chat-0", fx: 0.5, fy: 0.6, travel: 0.7 },
  { at: 6.7, to: "#chat-1", fx: 0.62, fy: 0.55, travel: 0.5 },
  { at: 8.25, to: "#chat-link", fx: 0.5, fy: 0.55, travel: 0.6, click: AT.link - 0.08, hover: true, shape: "hand" },
  { at: 10.15, to: "#nc-1", fx: 0.4, fy: 0.5, travel: 0.75, click: AT.mail - 0.08, hover: true },
  { at: 12.1, to: "#mail-1", fx: 0.55, fy: 0.5, travel: 0.7, click: AT.northwind - 0.08 },
  { at: 13.5, to: "#n1-edge", fx: 0.5, fy: 0.5, travel: 0.8, click: AT.oldNote - 0.08 },
  { at: 15.0, to: "#note-text", fx: 0.72, fy: 0.5, travel: 0.6, shape: "text" },
  { at: 19.9, to: "#note-text", fx: 0.8, fy: 0.3, travel: 0.4, shape: "text" },
  { at: 22.1, to: "#chat-2", fx: 0.6, fy: 0.5, travel: 0.7, click: AT.reread - 0.08 },
  { at: 26.0, to: "#chat-0", fx: 0.34, fy: 0.75, travel: 0.9 },
  { at: 28.3, to: "#chat-1", fx: 0.3, fy: 0.75, travel: 0.5 },
  { at: 30.4, to: "#chat-2", fx: 0.28, fy: 0.75, travel: 0.5 },
  { at: 32.2, to: "#mail-0", fx: 0.6, fy: 0.72, travel: 0.9 },
  { at: 33.7, to: "#mail-1", fx: 0.56, fy: 0.72, travel: 0.4 },
  { at: 35.1, to: "#mail-2", fx: 0.6, fy: 0.72, travel: 0.4 },
  { at: 37.55, to: "#doc-edge", fx: 0.5, fy: 0.5, travel: 0.75, click: AT.back - 0.08 },
  { at: 38.4, to: "#doc-sentence", fx: 0.8, fy: 2.6, travel: 0.6, shape: "text" },
  { at: 46.4, to: "#stream-0", fx: 0.16, fy: 0.5, travel: 0.9, click: AT.expand - 0.08, hover: true },
  { at: 48.0, to: "#stream-0", fx: 0.72, fy: 4.4, travel: 0.9 },
];

/** Minutes past midnight shown in the menu bar, as [film second, minute]. Between the last two the day runs fast. */
export const CLOCK: [number, number][] = [
  [0, 581], [2.9, 584], [6.0, 585], [9.2, 586], [11.3, 587], [14.5, 588], [19.3, 589], [22.9, 590],
  [25.3, 591], [30.0, 592], [34.8, 593], [AT.lapse, 594], [AT.lapseEnd, 988],
];
export const DAY = "Tue Mar 3";

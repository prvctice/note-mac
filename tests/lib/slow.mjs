// How many times longer a piece of the page's work may take on the machine under test than on a Mac in front of its
// player: the one allowance for every speed limit in the page tests (frame times, frame rates, long tasks).
// CI's machines are virtual Macs with no graphics chip, so canvases are drawn by the processor: the band's frame, 8 ms
// at most on a player's Mac, measured 13.5 to 20.8 ms there, and a drag in a window 14.5 fps against 20. Three times
// covers those and still fails on work that has grown several times over. NOTE_TEST_SLOW sets it by hand.
export const SLOW = Number(process.env.NOTE_TEST_SLOW) || (process.env.GITHUB_ACTIONS ? 3 : 1);

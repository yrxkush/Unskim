import { isWindowsPlatform } from "$lib/appIcon";

export const IS_WINDOWS = isWindowsPlatform();

export const MOD_KEY = IS_WINDOWS ? "Ctrl" : "⌘";
export const SHIFT_KEY = IS_WINDOWS ? "Shift" : "⇧";
export const ALT_KEY = IS_WINDOWS ? "Alt" : "⌥";
export const FILE_MANAGER_NAME = IS_WINDOWS ? "File Explorer" : "Finder";
export const TRANSPARENCY_SETTING_NAME = IS_WINDOWS
  ? "Windows Transparency effects"
  : "macOS Reduce transparency";
export const REDUCE_MOTION_NAME = IS_WINDOWS
  ? "Windows Animation effects"
  : "macOS Reduce motion";
export const CLAUDE_PLANS_LABEL = IS_WINDOWS
  ? String.raw`%USERPROFILE%\.claude\plans`
  : "~/.claude/plans";
export const CLI_INSTALL_LABEL = IS_WINDOWS
  ? String.raw`%LOCALAPPDATA%\Unskim\bin\unskim.exe`
  : "~/.local/bin/unskim";

/** Formats a shortcut chord using platform-native symbols (e.g. `⌘⇧O` vs `Ctrl+Shift+O`). */
export function formatShortcut(
  key: string,
  opts?: { shift?: boolean; alt?: boolean },
): string {
  if (IS_WINDOWS) {
    const parts = [MOD_KEY];
    if (opts?.alt) parts.push(ALT_KEY);
    if (opts?.shift) parts.push(SHIFT_KEY);
    parts.push(key);
    return parts.join("+");
  }
  return `${opts?.alt ? ALT_KEY : ""}${opts?.shift ? SHIFT_KEY : ""}${MOD_KEY}${key}`;
}

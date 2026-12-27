/**
 * Resolves which app icon asset to render inside the UI and favicon.
 * - On macOS: always defaults to the dark icon across Light/Sepia/Dark/High-contrast themes
 *   (the Dock icon separately follows macOS System Settings -> Icon & widget style).
 * - On Windows: follows the active theme polarity (light icon for light mode, dark icon for dark mode).
 */
export function isWindowsPlatform(): boolean {
  if (typeof navigator === "undefined") return false;
  return /win/i.test(navigator.userAgent);
}

export function resolveUiAppIcon(
  isWindows: boolean,
  resolvedIsDark: boolean,
): string {
  if (isWindows) {
    return resolvedIsDark
      ? "/icons/unskim-icon-dark.svg"
      : "/icons/unskim-icon-light.svg";
  }
  return "/icons/unskim-icon-dark.svg";
}

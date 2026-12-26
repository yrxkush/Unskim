const SPECIAL_NAMES = new Set(["skill.md", "readme.md", "index.md"]);

export function splitRelPathParts(relPath: string): string[] {
  return relPath.split(/[\\/]/).filter(Boolean);
}

export function isNestedSpecialFile(fileName: string, relPath: string): boolean {
  return (
    SPECIAL_NAMES.has(fileName.toLowerCase()) &&
    splitRelPathParts(relPath).length > 1
  );
}

export function formatParentFolder(
  relPath: string,
  projectName: string,
): string {
  const parts = splitRelPathParts(relPath);
  if (parts.length <= 1) return projectName;
  return parts[parts.length - 2];
}

export function formatDisplayFileName(
  fileName: string,
  relPath: string,
  projectName = "",
): string {
  if (isNestedSpecialFile(fileName, relPath)) {
    const folder = formatParentFolder(relPath, projectName);
    return folder ? `${folder} / ${fileName}` : fileName;
  }
  return fileName;
}

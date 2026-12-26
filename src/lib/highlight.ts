import hljs from "highlight.js/lib/core";
import bash from "highlight.js/lib/languages/bash";
import c from "highlight.js/lib/languages/c";
import cpp from "highlight.js/lib/languages/cpp";
import csharp from "highlight.js/lib/languages/csharp";
import css from "highlight.js/lib/languages/css";
import diff from "highlight.js/lib/languages/diff";
import dockerfile from "highlight.js/lib/languages/dockerfile";
import go from "highlight.js/lib/languages/go";
import graphql from "highlight.js/lib/languages/graphql";
import ini from "highlight.js/lib/languages/ini";
import java from "highlight.js/lib/languages/java";
import javascript from "highlight.js/lib/languages/javascript";
import json from "highlight.js/lib/languages/json";
import kotlin from "highlight.js/lib/languages/kotlin";
import lua from "highlight.js/lib/languages/lua";
import makefile from "highlight.js/lib/languages/makefile";
import markdown from "highlight.js/lib/languages/markdown";
import objectivec from "highlight.js/lib/languages/objectivec";
import perl from "highlight.js/lib/languages/perl";
import php from "highlight.js/lib/languages/php";
import plaintext from "highlight.js/lib/languages/plaintext";
import powershell from "highlight.js/lib/languages/powershell";
import python from "highlight.js/lib/languages/python";
import ruby from "highlight.js/lib/languages/ruby";
import rust from "highlight.js/lib/languages/rust";
import scala from "highlight.js/lib/languages/scala";
import scss from "highlight.js/lib/languages/scss";
import sql from "highlight.js/lib/languages/sql";
import swift from "highlight.js/lib/languages/swift";
import typescript from "highlight.js/lib/languages/typescript";
import xml from "highlight.js/lib/languages/xml";
import yaml from "highlight.js/lib/languages/yaml";

let initialized = false;

function ensureLanguages(): void {
  if (initialized) return;
  initialized = true;

  hljs.registerLanguage("bash", bash);
  hljs.registerLanguage("c", c);
  hljs.registerLanguage("cpp", cpp);
  hljs.registerLanguage("csharp", csharp);
  hljs.registerLanguage("css", css);
  hljs.registerLanguage("diff", diff);
  hljs.registerLanguage("dockerfile", dockerfile);
  hljs.registerLanguage("go", go);
  hljs.registerLanguage("graphql", graphql);
  hljs.registerLanguage("ini", ini);
  hljs.registerLanguage("java", java);
  hljs.registerLanguage("javascript", javascript);
  hljs.registerLanguage("json", json);
  hljs.registerLanguage("kotlin", kotlin);
  hljs.registerLanguage("lua", lua);
  hljs.registerLanguage("makefile", makefile);
  hljs.registerLanguage("markdown", markdown);
  hljs.registerLanguage("objectivec", objectivec);
  hljs.registerLanguage("perl", perl);
  hljs.registerLanguage("php", php);
  hljs.registerLanguage("plaintext", plaintext);
  hljs.registerLanguage("powershell", powershell);
  hljs.registerLanguage("python", python);
  hljs.registerLanguage("ruby", ruby);
  hljs.registerLanguage("rust", rust);
  hljs.registerLanguage("scala", scala);
  hljs.registerLanguage("scss", scss);
  hljs.registerLanguage("sql", sql);
  hljs.registerLanguage("swift", swift);
  hljs.registerLanguage("typescript", typescript);
  hljs.registerLanguage("xml", xml);
  hljs.registerLanguage("yaml", yaml);

  hljs.registerAliases(["sh", "zsh", "shell"], { languageName: "bash" });
  hljs.registerAliases(["js", "jsx"], { languageName: "javascript" });
  hljs.registerAliases(["ts", "tsx"], { languageName: "typescript" });
  hljs.registerAliases(["rs"], { languageName: "rust" });
  hljs.registerAliases(["py"], { languageName: "python" });
  hljs.registerAliases(["rb"], { languageName: "ruby" });
  hljs.registerAliases(["yml"], { languageName: "yaml" });
  hljs.registerAliases(["md"], { languageName: "markdown" });
  hljs.registerAliases(["toml"], { languageName: "ini" });
  hljs.registerAliases(["txt", "text"], { languageName: "plaintext" });
  hljs.registerAliases(["html", "svelte"], { languageName: "xml" });
  hljs.registerAliases(["objc"], { languageName: "objectivec" });
}

export function highlightCodeBlocks(container: HTMLElement): void {
  ensureLanguages();
  const blocks = container.querySelectorAll<HTMLElement>("pre > code");
  for (const block of blocks) {
    if (block.children.length > 0) continue;
    const langClass = Array.from(block.classList).find((cls) =>
      cls.startsWith("language-"),
    );
    if (!langClass) continue;
    const lang = langClass.slice("language-".length);
    if (lang === "mermaid") continue;
    if (!hljs.getLanguage(lang)) continue;
    hljs.highlightElement(block);
  }
}

// Chooses the e2e files that a set of changed paths needs, from the committed table tests/e2e/affected.json.
// A changed path that no rule names means the whole suite runs, and so does a change with no paths at all.

export interface AffectedRule {
  /** Globs over repo-relative paths: `*` stays in one folder, `**` crosses folders. */
  paths: string[];
  /** Spec file names in tests/e2e/, e.g. "card.e2e.ts". */
  specs: string[];
  /** Why the rule exists, printed nowhere but read by people who edit the table. */
  why?: string;
}

export interface AffectedTable {
  rules: AffectedRule[];
  /** Globs of changed paths that run no e2e file at all (docs, tickets, markdown). Optional. */
  ignore?: string[];
}

export interface PathReason {
  path: string;
  /** The specs the path selects, or null when no rule names it (the whole suite runs). */
  specs: string[] | null;
  /** True when the table's ignore list matches the path: it selects nothing and widens nothing. */
  ignored?: boolean;
}

export interface Selection {
  runAll: boolean;
  /** Spec file names to run, in the order of allSpecs. Every spec when runAll is true. */
  files: string[];
  reasons: PathReason[];
}

/** A repo-relative path with forward slashes and no leading "./". */
export function normalisePath(path: string): string {
  return path.replace(/\\/g, "/").replace(/^\.\//, "");
}

/** A regular expression for a glob over repo-relative paths. Every other character matches itself. */
export function globToRegExp(glob: string): RegExp {
  let source = "";
  for (let i = 0; i < glob.length; i++) {
    const char = glob[i];
    if (char === "*" && glob[i + 1] === "*") {
      if (glob[i + 2] === "/") {
        source += "(?:.*/)?";
        i += 2;
      } else {
        source += ".*";
        i += 1;
      }
    } else if (char === "*") {
      source += "[^/]*";
    } else if (char === "?") {
      source += "[^/]";
    } else {
      source += char.replace(/[.+^${}()|[\]\\]/g, "\\$&");
    }
  }
  return new RegExp(`^${source}$`);
}

/** The branch --affected diffs against: E2E_AFFECTED_BASE, else $INTEGRATION, else main. Not the upstream branch: a
 * pushed branch's upstream holds its own commits, so the diff would miss them. */
export function diffBase(env: Record<string, string | undefined>): string {
  return env.E2E_AFFECTED_BASE || env.INTEGRATION || "main";
}

export function selectE2eSpecs(changed: string[], table: AffectedTable, allSpecs: string[]): Selection {
  const matchers = table.rules.map((rule) => ({ rule, globs: rule.paths.map(globToRegExp) }));
  const chosen = new Set<string>();
  const reasons: PathReason[] = [];
  let unmatched = false;

  const ignore = (table.ignore ?? []).map(globToRegExp);
  for (const raw of changed) {
    const path = normalisePath(raw);
    if (ignore.some((glob) => glob.test(path))) {
      reasons.push({ path, specs: [], ignored: true });
      continue;
    }
    const hits = matchers.filter(({ globs }) => globs.some((glob) => glob.test(path)));
    if (hits.length === 0) {
      unmatched = true;
      reasons.push({ path, specs: null });
      continue;
    }
    const specs = [...new Set(hits.flatMap(({ rule }) => rule.specs))];
    for (const spec of specs) chosen.add(spec);
    reasons.push({ path, specs });
  }

  if (unmatched) {
    return { runAll: true, files: [...allSpecs], reasons };
  }
  // Only ignored paths changed: nothing runs. A change with no paths at all still runs the whole suite.
  if (chosen.size === 0 && reasons.length > 0) {
    return { runAll: false, files: [], reasons };
  }
  if (chosen.size === 0) {
    return { runAll: true, files: [...allSpecs], reasons };
  }
  return { runAll: false, files: allSpecs.filter((spec) => chosen.has(spec)), reasons };
}

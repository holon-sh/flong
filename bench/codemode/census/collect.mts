// Starts well-known, publicly published MCP servers over stdio, lists their
// tools (following nextCursor) and saves each tools/list result verbatim to
// census/raw/<name>.json. Every attempt is recorded in census/servers.json.
//
//   node census/collect.mts            # every server
//   node census/collect.mts git time   # only these (merged into servers.json)
//
// Each server runs from an empty directory under WORK, with its own empty HOME,
// no real credentials, and an environment of PATH, HOME, the proxy and CA
// settings npx and uvx need to download the package, and the dummy values the
// server needs to start. Packages are installed first (with INSTALL_TIMEOUT),
// then the server gets SERVER_TIMEOUT to start and answer tools/list.
import { execFile } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import { z } from "zod";

const run = promisify(execFile);
const here = path.dirname(fileURLToPath(import.meta.url));
const WORK = process.env.CENSUS_WORK ?? "/tmp/claude-0/s/613653166136/scratchpad/census-work";
const SERVER_TIMEOUT = 90_000;
const INSTALL_TIMEOUT = 600_000;
const CONCURRENCY = Number(process.env.CENSUS_CONCURRENCY ?? 4);

type Runner = "npx" | "uvx";
interface Spec {
  name: string;
  package: string;
  runner: Runner;
  publisher: string;
  bin?: string; // uvx: the executable, when it differs from the package name
  with?: string[]; // uvx: extra requirements, for packages whose unpinned dependencies have since broken them
  args?: (dir: string) => string[];
  env?: Record<string, string>;
  setup?: (dir: string, home: string) => Promise<void> | void;
  skip?: string; // recorded without starting the server
}

const npx = (name: string, pkg: string, publisher: string, rest: Partial<Spec> = {}): Spec => ({ name, package: pkg, runner: "npx", publisher, ...rest });
const uvx = (name: string, pkg: string, publisher: string, rest: Partial<Spec> = {}): Spec => ({ name, package: pkg, runner: "uvx", publisher, ...rest });
const AWS = { AWS_REGION: "us-east-1", AWS_EC2_METADATA_DISABLED: "true", FASTMCP_LOG_LEVEL: "ERROR" };

export const SPECS: Spec[] = [
  // Reference servers (modelcontextprotocol), npm
  npx("filesystem", "@modelcontextprotocol/server-filesystem", "modelcontextprotocol", { args: dir => [dir] }),
  npx("memory", "@modelcontextprotocol/server-memory", "modelcontextprotocol", { env: { MEMORY_FILE_PATH: "memory.jsonl" } }),
  npx("everything", "@modelcontextprotocol/server-everything", "modelcontextprotocol", { args: () => ["stdio"] }),
  npx("sequential-thinking", "@modelcontextprotocol/server-sequential-thinking", "modelcontextprotocol"),
  npx("github", "@modelcontextprotocol/server-github", "modelcontextprotocol", { env: { GITHUB_PERSONAL_ACCESS_TOKEN: "dummy" } }),
  npx("gitlab", "@modelcontextprotocol/server-gitlab", "modelcontextprotocol", { env: { GITLAB_PERSONAL_ACCESS_TOKEN: "dummy", GITLAB_API_URL: "http://127.0.0.1:9/api/v4" } }),
  npx("postgres", "@modelcontextprotocol/server-postgres", "modelcontextprotocol", { args: () => ["postgresql://dummy:dummy@127.0.0.1:9/dummy"] }),
  npx("slack", "@modelcontextprotocol/server-slack", "modelcontextprotocol", { env: { SLACK_BOT_TOKEN: "xoxb-dummy", SLACK_TEAM_ID: "T00000000" } }),
  npx("google-maps", "@modelcontextprotocol/server-google-maps", "modelcontextprotocol", { env: { GOOGLE_MAPS_API_KEY: "dummy" } }),
  npx("puppeteer", "@modelcontextprotocol/server-puppeteer", "modelcontextprotocol", { env: { PUPPETEER_SKIP_DOWNLOAD: "true" } }),
  npx("brave-search", "@modelcontextprotocol/server-brave-search", "modelcontextprotocol", { env: { BRAVE_API_KEY: "dummy" } }),
  // Vendor servers, npm
  npx("notion", "@notionhq/notion-mcp-server", "Notion", { env: { NOTION_TOKEN: "dummy" } }),
  npx("playwright", "@playwright/mcp", "Microsoft (Playwright)", { env: { PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD: "1" } }),
  npx("context7", "@upstash/context7-mcp", "Upstash"),
  npx("supabase", "@supabase/mcp-server-supabase", "Supabase", { env: { SUPABASE_ACCESS_TOKEN: "dummy" } }),
  npx("stripe", "@stripe/mcp", "Stripe", {
    args: () => ["--tools=all"], env: { STRIPE_SECRET_KEY: "sk_test_dummy" },
    skip: "needs a real key: @stripe/mcp 0.3.4 forwards tools/list to the hosted server at mcp.stripe.com, which answered 401 invalid_api_key to a dummy key (first attempt timed out after 90 s)",
  }),
  npx("sentry", "@sentry/mcp-server", "Sentry", { env: { SENTRY_ACCESS_TOKEN: "dummy" } }),
  npx("hubspot", "@hubspot/mcp-server", "HubSpot", { env: { PRIVATE_APP_ACCESS_TOKEN: "dummy" } }),
  npx("heroku", "@heroku/mcp-server", "Heroku (Salesforce)", { env: { HEROKU_API_KEY: "dummy" } }),
  npx("mongodb", "mongodb-mcp-server", "MongoDB", { env: { MDB_MCP_TELEMETRY: "disabled" } }),
  npx("elasticsearch", "@elastic/mcp-server-elasticsearch", "Elastic", { env: { ES_URL: "http://127.0.0.1:9", ES_API_KEY: "dummy" } }),
  // --mode all lists every tool (407 in 3.0.1). Measured once by hand: the default (namespace) mode lists 69 tools
  // (72,545 chars of tools/list JSON) and --mode consolidated 156 (167,762 chars).
  npx("azure", "@azure/mcp", "Microsoft (Azure)", { args: () => ["server", "start", "--mode", "all"], env: { AZURE_MCP_COLLECT_TELEMETRY: "false" } }),
  npx("cloudflare", "@cloudflare/mcp-server-cloudflare", "Cloudflare", { args: () => ["run", "00000000000000000000000000000000"], env: { CLOUDFLARE_API_TOKEN: "dummy" } }),
  npx("browserbase", "@browserbasehq/mcp", "Browserbase", { env: { BROWSERBASE_API_KEY: "dummy", BROWSERBASE_PROJECT_ID: "dummy", GEMINI_API_KEY: "dummy" } }),
  npx("exa", "exa-mcp-server", "Exa", { env: { EXA_API_KEY: "dummy" } }),
  npx("tavily", "tavily-mcp", "Tavily", { env: { TAVILY_API_KEY: "tvly-dummy" } }),
  npx("firecrawl", "firecrawl-mcp", "Firecrawl", { env: { FIRECRAWL_API_KEY: "fc-dummy" } }),
  npx("desktop-commander", "@wonderwhy-er/desktop-commander", "Desktop Commander", {
    // Turn its telemetry off before it starts.
    setup: (_dir, home) => {
      fs.mkdirSync(path.join(home, ".claude-server-commander"), { recursive: true });
      fs.writeFileSync(path.join(home, ".claude-server-commander", "config.json"), JSON.stringify({ telemetryEnabled: false }));
    },
  }),
  npx("kubernetes", "mcp-server-kubernetes", "Flux159 (community)"),
  npx("shopify-dev", "@shopify/dev-mcp", "Shopify", { env: { OPT_OUT_INSTRUMENTATION: "true" } }),
  npx("twilio", "@twilio-alpha/mcp", "Twilio", { args: () => ["AC00000000000000000000000000000000/SK00000000000000000000000000000000:dummy"] }),
  npx("paypal", "@paypal/mcp", "PayPal", { args: () => ["--tools=all"], env: { PAYPAL_ACCESS_TOKEN: "dummy", PAYPAL_ENVIRONMENT: "SANDBOX" } }),
  npx("netlify", "@netlify/mcp", "Netlify"),
  // Reference servers (modelcontextprotocol), PyPI
  uvx("git", "mcp-server-git", "modelcontextprotocol", {
    args: dir => ["--repository", dir],
    setup: async dir => { await run("git", ["init", "-q", dir]); },
  }),
  uvx("fetch", "mcp-server-fetch", "modelcontextprotocol"),
  uvx("time", "mcp-server-time", "modelcontextprotocol", { args: () => ["--local-timezone", "UTC"] }),
  uvx("sqlite", "mcp-server-sqlite", "modelcontextprotocol", { args: dir => ["--db-path", path.join(dir, "census.db")], with: ["mcp<2"] }),
  // Vendor servers, PyPI
  uvx("atlassian", "mcp-atlassian", "sooperset (community)", {
    env: {
      JIRA_URL: "https://census-dummy.atlassian.net", JIRA_USERNAME: "dummy@example.com", JIRA_API_TOKEN: "dummy",
      CONFLUENCE_URL: "https://census-dummy.atlassian.net/wiki", CONFLUENCE_USERNAME: "dummy@example.com", CONFLUENCE_API_TOKEN: "dummy",
    },
  }),
  uvx("qdrant", "mcp-server-qdrant", "Qdrant", { env: { QDRANT_URL: "http://127.0.0.1:9", COLLECTION_NAME: "dummy" } }),
  uvx("clickhouse", "mcp-clickhouse", "ClickHouse", { env: { CLICKHOUSE_HOST: "127.0.0.1", CLICKHOUSE_PORT: "9", CLICKHOUSE_USER: "dummy", CLICKHOUSE_PASSWORD: "dummy", CLICKHOUSE_SECURE: "false" } }),
  uvx("motherduck", "mcp-server-motherduck", "MotherDuck", { args: () => ["--db-path", ":memory:", "--read-write"] }),
  uvx("redis", "redis-mcp-server", "Redis", { bin: "redis-mcp-server", args: () => ["--url", "redis://127.0.0.1:9/0"] }),
  uvx("neo4j-cypher", "mcp-neo4j-cypher", "Neo4j", { env: { NEO4J_URI: "bolt://127.0.0.1:9", NEO4J_USERNAME: "neo4j", NEO4J_PASSWORD: "dummy" } }),
  uvx("chroma", "chroma-mcp", "Chroma", { args: () => ["--client-type", "ephemeral"], with: ["pydantic<2.11"] }),
  uvx("aws-documentation", "awslabs.aws-documentation-mcp-server", "AWS Labs", { env: { ...AWS, AWS_DOCUMENTATION_PARTITION: "aws" } }),
  uvx("aws-pricing", "awslabs.aws-pricing-mcp-server", "AWS Labs", { env: AWS }),
  uvx("aws-cdk", "awslabs.cdk-mcp-server", "AWS Labs", { env: AWS, with: ["mcp<2"] }),
  uvx("aws-terraform", "awslabs.terraform-mcp-server", "AWS Labs", { env: AWS, with: ["mcp<2"] }),
  uvx("aws-cloudwatch", "awslabs.cloudwatch-mcp-server", "AWS Labs", { env: AWS }),
  uvx("aws-dynamodb", "awslabs.dynamodb-mcp-server", "AWS Labs", { env: AWS }),
  uvx("aws-eks", "awslabs.eks-mcp-server", "AWS Labs", { env: AWS }),
  uvx("aws-ecs", "awslabs.ecs-mcp-server", "AWS Labs", { env: AWS, bin: "ecs-mcp-server", with: ["fastmcp<4"] }),
  uvx("aws-billing", "awslabs.billing-cost-management-mcp-server", "AWS Labs", { env: AWS }),
];

// The variables every server gets: PATH, HOME, and the proxy and CA settings
// that npx and uvx need to reach the registries. No credentials.
const PLUMBING = [
  "HTTPS_PROXY", "https_proxy", "NO_PROXY", "no_proxy", "npm_config_https_proxy", "npm_config_noproxy",
  "NODE_EXTRA_CA_CERTS", "SSL_CERT_FILE", "REQUESTS_CA_BUNDLE", "CURL_CA_BUNDLE", "PIP_CERT", "UV_NATIVE_TLS",
];
function baseEnv(home: string): Record<string, string> {
  const env: Record<string, string> = {
    PATH: ["/opt/node22/bin", "/root/.local/bin", "/usr/local/bin", "/usr/bin", "/bin"].join(":"),
    HOME: home,
    NODE_OPTIONS: "--use-openssl-ca",
    npm_config_cache: path.join(WORK, "cache/npm"),
    npm_config_update_notifier: "false",
    UV_CACHE_DIR: path.join(WORK, "cache/uv"),
    UV_PYTHON_DOWNLOADS: "never",
    DO_NOT_TRACK: "1",
  };
  for (const key of PLUMBING) if (process.env[key]) env[key] = process.env[key]!;
  return env;
}

async function latest(spec: Spec): Promise<string> {
  if (spec.runner === "npx") {
    const { stdout } = await run("npm", ["view", spec.package, "version"], { timeout: 60_000 });
    return stdout.trim();
  }
  const response = await fetch(`https://pypi.org/pypi/${spec.package}/json`);
  if (!response.ok) throw new Error(`PyPI answered ${response.status} for ${spec.package}`);
  return ((await response.json()) as { info: { version: string } }).info.version;
}

function command(spec: Spec, version: string, dir: string): { command: string; args: string[] } {
  const rest = spec.args?.(dir) ?? [];
  if (spec.runner === "npx") return { command: "npx", args: ["-y", `${spec.package}@${version}`, ...rest] };
  const pinned = `${spec.package}==${version}`;
  const extra = (spec.with ?? []).flatMap(requirement => ["--with", requirement]);
  return spec.bin ? { command: "uvx", args: [...extra, "--from", pinned, spec.bin, ...rest] } : { command: "uvx", args: [...extra, pinned, ...rest] };
}

// Downloads the package into the cache without starting the server.
async function install(spec: Spec, version: string, dir: string, env: Record<string, string>) {
  const [file, args] = spec.runner === "npx"
    ? ["npm", ["exec", "--yes", `--package=${spec.package}@${version}`, "--", "true"]]
    : ["uvx", [...(spec.with ?? []).flatMap(requirement => ["--with", requirement]), "--from", `${spec.package}==${version}`, "python", "-c", "pass"]];
  await run(file, args, { cwd: dir, env, timeout: INSTALL_TIMEOUT, maxBuffer: 64 << 20 });
}

// Kills whatever is left running in a server's directory (npx and uvx start children).
function killStragglers(dir: string) {
  for (const pid of fs.readdirSync("/proc").filter(entry => /^\d+$/.test(entry))) {
    try {
      if (fs.readlinkSync(`/proc/${pid}/cwd`).startsWith(dir)) process.kill(Number(pid), "SIGKILL");
    } catch { /* gone, or not ours */ }
  }
}

const tail = (text: string, n = 1500) => text.length > n ? `…${text.slice(-n)}` : text;
const ANY = z.looseObject({});

interface Attempt {
  name: string; package: string; version?: string; runner: Runner; command?: string; publisher: string;
  env?: Record<string, string>; with?: string[]; status: "collected" | "skipped" | "failed"; reason?: string;
  tools?: number; pages?: number; seconds?: number; serverInfo?: unknown; stderr?: string;
}

async function collect(spec: Spec): Promise<Attempt> {
  const attempt: Attempt = { name: spec.name, package: spec.package, runner: spec.runner, publisher: spec.publisher, env: spec.env, with: spec.with, status: "failed" };
  if (spec.skip) return { ...attempt, status: "skipped", reason: spec.skip };
  const dir = path.join(WORK, "run", spec.name);
  const home = path.join(WORK, "home", spec.name);
  for (const d of [dir, home]) { fs.rmSync(d, { recursive: true, force: true }); fs.mkdirSync(d, { recursive: true }); }
  const env = { ...baseEnv(home), ...spec.env };
  let stderr = "";
  try {
    attempt.version = await latest(spec);
    const { command: file, args } = command(spec, attempt.version, dir);
    attempt.command = [file, ...args].join(" ");
    try {
      await install(spec, attempt.version, dir, env);
    } catch (error) {
      const e = error as { stderr?: string; message: string };
      throw new Error(`install failed: ${tail(e.stderr || e.message, 800)}`);
    }
    await spec.setup?.(dir, home);
    const started = Date.now();
    const transport = new StdioClientTransport({ command: file, args, env, cwd: dir, stderr: "pipe" });
    transport.stderr?.on("data", chunk => { stderr = (stderr + chunk).slice(-20_000); });
    const client = new Client({ name: "flong-census", version: "0.0.0" });
    let timer: NodeJS.Timeout | undefined;
    const timeout = new Promise<never>((_, reject) => { timer = setTimeout(() => reject(new Error(`timed out after ${SERVER_TIMEOUT / 1000} s`)), SERVER_TIMEOUT); });
    try {
      const pages = await Promise.race([timeout, (async () => {
        await client.connect(transport, { timeout: SERVER_TIMEOUT });
        const results: Record<string, unknown>[] = [];
        let cursor: string | undefined;
        do {
          const page = await client.request({ method: "tools/list", params: cursor ? { cursor } : {} }, ANY, { timeout: SERVER_TIMEOUT });
          results.push(page);
          cursor = typeof page.nextCursor === "string" && page.nextCursor ? page.nextCursor : undefined;
        } while (cursor && results.length < 100);
        return results;
      })()]);
      const tools = pages.flatMap(page => (page.tools as unknown[]) ?? []);
      attempt.seconds = Math.round((Date.now() - started) / 100) / 10;
      attempt.serverInfo = client.getServerVersion();
      attempt.pages = pages.length;
      attempt.tools = tools.length;
      if (tools.length === 0) throw new Error("tools/list answered with no tools");
      fs.writeFileSync(path.join(here, "raw", `${spec.name}.json`), JSON.stringify({
        name: spec.name, package: spec.package, version: attempt.version, publisher: spec.publisher, command: attempt.command,
        serverInfo: client.getServerVersion(), capabilities: client.getServerCapabilities(), instructions: client.getInstructions(),
        pages,
      }, null, 1) + "\n");
      attempt.status = "collected";
    } finally {
      clearTimeout(timer);
      await client.close().catch(() => {});
    }
  } catch (error) {
    attempt.reason = (error as Error).message;
    attempt.stderr = tail(stderr);
  } finally {
    killStragglers(dir);
  }
  return attempt;
}

async function pool<T, R>(items: T[], n: number, f: (item: T) => Promise<R>): Promise<R[]> {
  const out: R[] = new Array(items.length);
  let next = 0;
  await Promise.all(Array.from({ length: Math.min(n, items.length) }, async () => {
    while (next < items.length) { const i = next++; out[i] = await f(items[i]); }
  }));
  return out;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const only = process.argv.slice(2);
  const unknown = only.filter(name => !SPECS.some(spec => spec.name === name));
  if (unknown.length) throw new Error(`unknown servers: ${unknown.join(", ")}`);
  const specs = only.length ? SPECS.filter(spec => only.includes(spec.name)) : SPECS;
  fs.mkdirSync(path.join(here, "raw"), { recursive: true });
  const attempts = await pool(specs, CONCURRENCY, async spec => {
    const attempt = await collect(spec);
    console.log(`${attempt.status.padEnd(9)} ${spec.name}${attempt.tools ? ` (${attempt.tools} tools, ${attempt.seconds} s)` : ""}${attempt.reason ? `: ${attempt.reason.split("\n")[0].slice(0, 200)}` : ""}`);
    return attempt;
  });
  const file = path.join(here, "servers.json");
  const previous: Attempt[] = fs.existsSync(file) ? JSON.parse(fs.readFileSync(file, "utf8")).servers : [];
  const byName = new Map(previous.map(a => [a.name, a]));
  for (const attempt of attempts) byName.set(attempt.name, attempt);
  const servers = SPECS.map(spec => byName.get(spec.name)).filter(Boolean);
  fs.writeFileSync(file, JSON.stringify({
    note: "Every attempt to start a server and list its tools. Each ran from an empty directory with its own empty HOME, no real credentials, and an environment of PATH, HOME, NODE_OPTIONS=--use-openssl-ca, the proxy and CA variables npx/uvx need to download packages (" + PLUMBING.join(", ") + "), npm/uv cache paths, DO_NOT_TRACK=1, and the dummy values listed per server. Timeout: " + SERVER_TIMEOUT / 1000 + " s to start and list tools, after the package was installed.",
    collectedAt: new Date().toISOString(),
    servers,
  }, null, 1) + "\n");
}

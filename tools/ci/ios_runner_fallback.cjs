// The macOS job timeout does not include its runner queue. This job runs on
// Ubuntu so a queued Silicon build can be retried on a standard Intel runner.
const ARM_JOB = "Build IPA (macos-15)";

function phase(job) {
  if (!job) return "queued";
  if (
    job.runner_name ||
    job.runner_id > 0 ||
    job.status === "in_progress" ||
    (job.steps || []).some((step) => step.started_at)
  ) return "started";
  if (job.status === "completed") return job.conclusion;
  return job.status;
}

async function monitor({
  api, repository, runId, attempt, ref, workflowSha, sourceSha, profile,
  now = Date.now,
  sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
  log = console.log,
  waitMs = 5 * 60 * 1000,
}) {
  const root = `/repos/${repository}`;
  const runPath = `${root}/actions/runs/${runId}`;
  const run = await api("GET", runPath);
  const started = Date.parse(run.run_started_at || run.created_at);
  if (!Number.isFinite(started)) throw new Error("GitHub returned no workflow start time.");
  const deadline = started + waitMs;
  const getPhase = async () => {
    const { jobs } = await api("GET", `${runPath}/attempts/${attempt}/jobs?per_page=100`);
    return phase(jobs.find((job) => job.name === ARM_JOB));
  };
  const done = (state) => ["started", "success", "skipped", "cancelled"].includes(state);

  log("Waiting up to five minutes for an Apple Silicon runner.");
  while (true) {
    const state = await getPhase();
    if (done(state)) {
      log(`Silicon job: ${state}; no Intel retry needed.`);
      return state;
    }
    // A failure before any runner was allocated can be retried immediately.
    if (["failure", "timed_out", "startup_failure"].includes(state) || now() >= deadline) break;
    await sleep(Math.min(15000, Math.max(0, deadline - now())));
  }

  // Never let an older watchdog replace a newer push on the same branch/tag.
  const refPath = ref.replace(/^refs\//, "").split("/").map(encodeURIComponent).join("/");
  const current = await api("GET", `${root}/git/ref/${refPath}`);
  if (current.object.sha !== workflowSha) {
    log("The ref moved to a newer commit; leaving it to the newer workflow.");
    return "superseded";
  }
  // Recheck after the ref request: Silicon may have acquired a runner meanwhile.
  const lastPhase = await getPhase();
  if (done(lastPhase)) return lastPhase;

  await api("POST", `${root}/actions/workflows/${run.workflow_id}/dispatches`, {
    ref: ref.replace(/^refs\/(heads|tags)\//, ""),
    inputs: { runner: "intel", profile, source_sha: sourceSha },
  });
  log("Intel retry requested. It replaces this queued run through workflow concurrency.");
  return "dispatched";
}

async function main() {
  const env = process.env;
  for (const key of [
    "GH_TOKEN", "GITHUB_REPOSITORY", "GITHUB_RUN_ID", "GITHUB_RUN_ATTEMPT",
    "GITHUB_REF", "GITHUB_SHA", "IOS_SOURCE_SHA", "IOS_PROFILE",
  ]) {
    if (!env[key]) throw new Error(`Missing ${key}.`);
  }
  if (!/^[a-f0-9]{40}$/.test(env.IOS_SOURCE_SHA)) throw new Error("Invalid source commit.");
  if (!["standard", "jailbreak"].includes(env.IOS_PROFILE)) throw new Error("Invalid IPA profile.");

  const api = async (method, path, body) => {
    for (let retry = 0; retry < 3; retry++) {
      const response = await fetch(`${env.GITHUB_API_URL || "https://api.github.com"}${path}`, {
        method,
        headers: {
          Accept: "application/vnd.github+json",
          Authorization: `Bearer ${env.GH_TOKEN}`,
          "Content-Type": "application/json",
          "X-GitHub-Api-Version": "2022-11-28",
        },
        body: body ? JSON.stringify(body) : undefined,
        signal: AbortSignal.timeout(30000),
      });
      if (response.status >= 500 && retry < 2) {
        await new Promise((resolve) => setTimeout(resolve, 2000 * (retry + 1)));
        continue;
      }
      if (!response.ok) throw new Error(`GitHub API ${method} ${path}: HTTP ${response.status}`);
      return response.status === 204 ? undefined : response.json();
    }
  };
  const result = await monitor({
    api, repository: env.GITHUB_REPOSITORY, runId: env.GITHUB_RUN_ID,
    attempt: env.GITHUB_RUN_ATTEMPT, ref: env.GITHUB_REF,
    workflowSha: env.GITHUB_SHA, sourceSha: env.IOS_SOURCE_SHA, profile: env.IOS_PROFILE,
  });
  if (result === "dispatched" && env.GITHUB_STEP_SUMMARY) {
    const url = `${env.GITHUB_SERVER_URL || "https://github.com"}/${env.GITHUB_REPOSITORY}/actions/workflows/ios-build.yml`;
    require("node:fs").appendFileSync(env.GITHUB_STEP_SUMMARY,
      `### Retrying on Intel\n\nSilicon did not acquire a runner. A new Intel run builds commit \`${env.IOS_SOURCE_SHA}\` with profile \`${env.IOS_PROFILE}\`. This run may appear cancelled when its retry starts. Download the IPA from the [new Intel run](${url}).\n`);
  }
}

module.exports = { monitor };

if (require.main === module) {
  main().catch((error) => {
    console.error(`::warning::Runner fallback unavailable: ${error.message}. In Run workflow, choose runner=intel to retry manually. The original Silicon job has not been cancelled by this script.`);
    process.exitCode = 1;
  });
}

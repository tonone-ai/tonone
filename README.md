# Tonone

<a href="https://github.com/tonone-ai/tonone/releases/latest"><img src="https://img.shields.io/github/v/release/tonone-ai/tonone?label=version&color=green"></a> <img src="https://img.shields.io/badge/license-MIT-green"> <img src="https://img.shields.io/badge/works%20with-Claude%20Code%20%7C%20Copilot%20CLI%20%7C%20Grok%20Build%20%7C%20Codex%20%7C%20Cursor%20%7C%20Capy-blue"> <a href="https://github.com/tonone-ai/tonone/stargazers"><img src="https://img.shields.io/github/stars/tonone-ai/tonone?style=social"></a>

**Founder + Tonone = whole company.**

140 specialist agents in 15 teams, plus 576 skills, for Claude Code, GitHub Copilot CLI, Grok Build, Codex, Cursor, Antigravity and Capy. Tell the lead what you're building. It scopes the work into depth tiers, shows which specialists each tier uses and what it costs, then runs the one you pick. MIT licensed.

```bash
claude plugin marketplace add tonone-ai/tonone
claude plugin install tonone@tonone-ai
```

Want it lean? `tonone-core` is the 15-agent engineering team with 85 skills, about 5,600 tokens of startup context versus about 37,500 for the full roster:

```bash
claude plugin install tonone-core@tonone-ai
```

### Tonone for Mac & iPhone Remote

Want the full 140-specialist team in a native Mac app with isolated Seatbelt sandboxes, autonomous Goals, multi-provider failover (Claude, Codex, Antigravity), live usage/limit tracking, Ed25519-signed Proof Cards, and zero-knowledge E2EE iPhone remote control?

```bash
brew install --cask tonone-ai/tap/tonone
```

Or download directly at **[tonone.ai/download](https://tonone.ai/download)** (starts free, bring your own AI accounts, zero token markup).

<p align="center"><img src="assets/demo-apex-plan.svg" alt="Apex, the engineering lead, answering /apex-plan for user authentication with S, M, L and XL options, each listing the specialists involved, the token budget and the cost" width="640"></p>

<p align="center"><sub>Real <code>/apex-plan</code> output. Engineering, product, revenue, marketing, finance, people, operations, support, legal, design, data science, security operations, developer experience, infrastructure and AI operations each have their own team.</sub></p>

## The idea

A solo founder used to have one choice: stay small, or hire. Now there's a third path.

Tonone is an open-source AI team you install into Claude Code. Not a generalist assistant — specialists. Each agent owns one domain deeply: infrastructure, security, user research, product strategy, growth, legal, brand, ML, IAM, API design. They share context, hand off cleanly, and produce work you can ship.

The engineering team (15 agents) builds and ships. The product team (8 agents) decides what to build and why. The revenue team (8 agents) sells and retains. The marketing team (8 agents) brings in demand. The finance team (8 agents) keeps the books and the runway. The people team (8 agents) hires and grows the team. The operations team (8 agents) keeps the company running. The support team (8 agents) looks after customers. The legal team (10 agents) de-risks every move. The design team (10 agents) makes it beautiful and accessible. The data science team (10 agents) turns data into decisions. The security operations team (10 agents) keeps everything safe. The developer experience team (10 agents) ensures external developers succeed. The infrastructure specialist team (10 agents) runs the cloud in depth. The AI operations team (9 agents) ships models to production. Together, one founder can run what used to take a company.

## Install

**Prerequisites:** [Claude Code](https://docs.anthropic.com/en/docs/claude-code) v1.0+

From your terminal:

```bash
claude plugin marketplace add tonone-ai/tonone
claude plugin install tonone@tonone-ai
```

Or inside an active Claude Code session:

```text
/plugin marketplace add tonone-ai/tonone
/plugin install tonone@tonone-ai
```

Installing the full roster pulls in all 140 agents, and every skill and agent description is listed at session start: ~37,500 tokens (estimated chars/4 via `scripts/measure-context.py`).
**Recommended next step: run `/apex-profile`** to scope the roster to what the project needs. The `web-app` preset (7 agents) costs ~3,300 tokens, about 11x less.

### GitHub Copilot CLI

Copilot CLI reads the same `.claude-plugin/marketplace.json`, so the install has the same shape (checked on Copilot CLI 1.0.118):

```bash
copilot plugin marketplace add tonone-ai/tonone
copilot plugin install tonone-core@tonone-ai      # or tonone@tonone-ai for the full roster
```

Skills load as `/skills` entries (85 for `tonone-core`, every skill for `tonone`). Agents are not loaded from the plugin: Copilot documents `.agent.md` and our plugin agents are plain `.md`. Copy the portable ones, which carry no Claude-only `model:` key (**agent loading untested** against a live Copilot session):

```bash
git clone https://github.com/tonone-ai/tonone && cd tonone
mkdir -p .github/agents && cp -n portable/agents/*.md .github/agents/
```

The Claude Code hooks (status bar, skill gate, update check) are not part of the Copilot install.

### Grok Build

Grok Build installs Claude Code plugins as they are (checked on Grok 1.0.98 with `grok inspect`: all 140 agents as `tonone:<agent>` and every skill load from the full plugin; `tonone-core` gives 15 agents and 85 skills):

```bash
grok plugin install tonone-ai/tonone --trust
```

Grok runs Claude-format plugin hooks too. The ones that edit Claude Code's own settings (status bar, skill gate, update check, star ask, onboarding banner) exit without doing anything outside Claude Code (`hooks/host.js`). The guard hooks (`warden-guard`, `apex-guard`) still run.

**Grok Bot** is xAI's cloud assistant, not a coding CLI, and has no SKILL.md or plugin import. Its only documented extension route is MCP: add a custom connector of type Remote HTTPS with `https://tonone.ai/mcp` for read-only lookup of agents and skills (it does not run them). Untested.

### Codex, Cursor, Antigravity, Capy

All three read the same `SKILL.md` files and `AGENTS.md`, but each has its own agent format and plugin manifest. `scripts/gen-platforms.py` derives those into `portable/` (agents without Claude-only `model:`/`tools:` keys, Codex TOML agents, and a `tonone-core` plugin: 15 agents, 85 skills, no hooks). Skills that need Claude's plugin root (`apex-review`, `tonone-doctor`) are left out of it.

```bash
git clone https://github.com/tonone-ai/tonone && cd tonone
```

**Codex CLI** (untested against a live Codex)

```bash
codex plugin marketplace add tonone-ai/tonone        # then /plugins -> tonone-core
mkdir -p ~/.codex/agents && cp -n portable/codex/agents/*.toml ~/.codex/agents/   # all 140 agents, user-wide
```

**Cursor** (untested against a live Cursor): Customize -> From GitHub Repository -> `tonone-ai/tonone` (reads `.cursor-plugin/marketplace.json`). All 140 agents: `mkdir -p .cursor/agents && cp -n portable/agents/*.md .cursor/agents/`.

**Capy**: Settings -> MCP & plugins -> From GitHub repository -> `https://github.com/tonone-ai/tonone/tree/main/portable/capy`. Installs the 85 core skills, an `apex` router skill (routes to the `apex-*` skills and carries the 15 core agent definitions for dispatch as Capy subagents), plus the `tonone` MCP server (`npx -y tonone-mcp`, which routes to all 140 agents and 576 skills). Capy ignores plugin hooks and subagents, so those are Claude Code only. Updates need Sync in Capy.

Want the whole roster in Capy? Install `https://github.com/tonone-ai/tonone/tree/main/portable/capy-full` instead: every skill in the tree plus a `tonone-router` skill carrying all 140 agent personas for dispatch as Capy subagents, and the same MCP server. It is ~4.8 MB across ~780 files, and every skill description loads at session start (~37,500 tokens), so `portable/capy` stays the lean default.

Both plugin installs only reach a thread that runs on a Capy cloud machine. In a thread on your own computer, through the Capy desktop app, Capy loads neither plugin skills nor the plugin's STDIO server, so the install looks empty and `$apex` finds nothing. Use Drive skills there instead — they work in every thread and project:

```bash
python scripts/install-capy-skills.py --dry-run    # report, write nothing
python scripts/install-capy-skills.py              # personal Drive scope
python scripts/install-capy-skills.py --drive ~/.capy/drive/project-tn --update
```

The script copies the same generated skills, skips files that already exist unless `--update` is passed, and mirrors `docs/output-kit.md`. Open a new thread afterwards.

**Antigravity** (validated and installed with `agy`)

```bash
git clone --depth 1 https://github.com/tonone-ai/tonone && cd tonone   # paths below are relative to the repo root
agy plugin install ./portable/tonone-core
mkdir -p .agents/agents && cp -n portable/agents/*.md .agents/agents/            # all 140 agents
```

`cp -n` never overwrites an agent you already have with the same name. Only the 15 engineering agents' skills ship in `tonone-core`; the rest are persona prompts that name skills you add with `npx skills add` (below).

Verified: `agy plugin validate --strict` passes and `agy plugin install` loads 15 agents and 83 skills. For Codex and Cursor the TOML parses and the manifests follow the published docs; neither tool was run. Skills still say `AskUserQuestion` and slash commands; the host maps these to its own equivalents. The plugin carries `docs/output-kit.md` and the `team/*/reference` files its skills cite.

### Skills only, any agent (`npx`)

Install just the skills into Claude Code, Cursor, Codex, or any agent the [skills CLI](https://skills.sh) supports. No agents, hooks, or status line:

```bash
npx skills add tonone-ai/tonone                  # pick interactively
npx skills add tonone-ai/tonone --skill warden-audit
```

### MCP server

[`tonone-mcp`](mcp/README.md) lets any MCP client ask which of the 140 agents and 576 skills fits a task. Read-only, no credentials:

```bash
claude mcp add tonone -- npx -y tonone-mcp
```

### Pairs well with

[elephant](https://github.com/tonone-ai/elephant) gives Claude Code persistent per-repo memory in a committed `ELEPHANT.md`, so decisions and traps from one session carry into the next. Same authors, separate plugin:

```bash
claude plugin marketplace add tonone-ai/elephant
claude plugin install elephant@elephant
```

## Usage

```text
> /apex-plan Build a real-time analytics platform for our IoT fleet
> /helm-brief Define the next product sprint
> /forge-infra Set up cloud infrastructure for a new SaaS product
> /spine-api Design a REST API for user management
> /warden-audit Run a full security audit on this codebase
> /echo-interview Run a user research session
> /crest-roadmap Build a product roadmap
> /mint-runway How long is our runway and how do we extend it?
> /folk-hire Build a hiring pipeline for a senior engineer
> /brace-sla Define our support SLA tiers
> /bind-gap Run a SOC2 gap analysis
> /hue-palette Design a color palette with WCAG-compliant contrast
> /feat-engineer Design a feature engineering pipeline for churn prediction
> /red-pentest Plan a penetration test against our staging environment
> /guide-write Write API reference docs for our new webhook endpoint
> /kube-design Design a Kubernetes cluster architecture for our workload
> /evals-harness Design an eval harness for our RAG pipeline
```

Every specialist ships in three modes:

| Mode       | What It Means                                         | Example Skills                                                  |
| ---------- | ----------------------------------------------------- | --------------------------------------------------------------- |
| **Build**  | Create from scratch — production-ready, not tutorials | `/forge-infra`, `/spine-api`, `/prism-ui`, `/touch-app`         |
| **Review** | Audit and fix existing systems                        | `/warden-audit`, `/relay-audit`, `/prism-audit`, `/vigil-check` |
| **Recon**  | Survey a domain for system takeover                   | `/forge-recon`, `/spine-recon`, `/flux-recon`, `/apex-takeover` |

### The Leads

**Apex** leads the engineering team. Tell it what you're building:

```text
You: "Build user authentication for our SaaS"

Apex: I see 3 ways to approach this:

  S — Quick & focused (Spine + Warden, ~30K tokens, ~$0.05)
      Basic JWT auth with security review.

  M — Solid implementation (Spine + Warden + Flux + Relay, ~120K tokens, ~$0.20)
      Auth + session management + user schema + CI tests.

  L — Full build-out (+ Vigil + Atlas, ~250K tokens, ~$0.45)
      Everything in M + monitoring + documentation.

  My recommendation: M. Which level?
```

**Helm** is the head of product. It orchestrates research, strategy, design, and marketing — then hands off a structured brief to Apex when it's time to build.

Beyond the two leads, `/apex-route` reaches any specialist on demand — even ones not currently installed in a scoped roster — so a `/apex-profile`-trimmed project never loses access to the full 140-agent bench.

### System Takeover

Inherited a codebase? Apex runs parallel reconnaissance across all specialists:

```text
> /apex-takeover

Phase 1 — Recon (parallel):
  Atlas maps the architecture
  Forge inventories infrastructure
  Relay assesses the pipeline
  Warden scans for security issues
  Vigil checks observability

Phase 2 — Deep dive (targeted):
  Spine reviews backend quality
  Flux assesses database health
  Prism audits frontend

Phase 3 — Takeover report:
  System map, risk assessment, quick wins, roadmap
```

## The Team

### Engineering — 15 agents

| Agent      | Hat                         | What They Do                                                  |
| ---------- | --------------------------- | ------------------------------------------------------------- |
| **Apex**   | Engineering Lead            | Orchestrates the team, scopes work, controls depth and budget |
| **Forge**  | Infrastructure              | Cloud services, networking, IaC, cost optimization            |
| **Relay**  | DevOps                      | CI/CD, deployments, GitOps, developer experience              |
| **Spine**  | Backend                     | APIs, system design, performance, distributed systems         |
| **Flux**   | Data                        | Databases, migrations, pipelines, data modeling               |
| **Warden** | Security                    | IAM, secrets, compliance, threat modeling                     |
| **Vigil**  | Observability + Reliability | Monitoring, alerting, SRE, incident response, SLOs            |
| **Prism**  | Frontend/DX                 | UI, internal tools, developer portals                         |
| **Cortex** | ML/AI                       | Model training, MLOps, feature engineering, LLM integration   |
| **Touch**  | Mobile                      | Native iOS/Android, cross-platform, app stores                |
| **Volt**   | Embedded/IoT                | Firmware, microcontrollers, edge computing, protocols         |
| **Atlas**  | Knowledge Engineering       | Architecture docs, ADRs, API specs, system diagrams           |
| **Lens**   | Data Analytics & BI         | Dashboards, metrics design, reporting, data storytelling      |
| **Proof**  | QA & Testing                | Test strategy, E2E suites, integration testing, flaky triage  |
| **Pave**   | Platform Engineering        | Developer experience, golden paths, service catalogs          |

### Product — 8 agents

| Agent     | Hat               | What They Do                                                    |
| --------- | ----------------- | --------------------------------------------------------------- |
| **Helm**  | Head of Product   | Orchestrates the product team, writes briefs, hands off to Apex |
| **Echo**  | User Research     | User interviews, personas, Jobs-to-Be-Done, feedback synthesis  |
| **Lumen** | Product Analytics | Metrics frameworks, funnel analysis, OKRs, A/B test design      |
| **Draft** | UX Design         | User flows, information architecture, wireframes                |
| **Form**  | Visual Design     | Brand identity, color systems, typography, design system        |
| **Crest** | Product Strategy  | Roadmap planning, prioritization, competitive analysis          |
| **Pitch** | Product Marketing | Positioning, messaging, value prop, GTM, launch copy            |
| **Surge** | Growth            | Acquisition channels, activation funnels, retention playbooks   |

### Revenue — 8 agents

| Agent      | Hat                              | What They Do                                                                                                 |
| ---------- | -------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| **Deal**   | Revenue & Sales                  | B2B pipeline, deal strategy, pricing, sales playbooks, enterprise closing                                    |
| **Keep**   | Customer Success                 | Onboarding optimization, health scoring, expansion revenue, churn prevention                                 |
| **Rev**    | Chief Revenue Officer            | Revenue strategy, GTM org design, quota and capacity planning, board revenue narrative, team orchestration   |
| **Quota**  | Revenue Operations               | Forecasting, pipeline hygiene, CRM architecture, territory and quota design, sales-to-finance reconciliation |
| **Scout**  | Sales Development Representative | ICP and persona definition, prospect lists, outbound sequences, lead qualification, SDR-to-AE handoff        |
| **Demo**   | Solutions Engineer               | Technical discovery, demo design, POCs and pilots, security questionnaires, RFP technical responses          |
| **Coach**  | Sales Enablement                 | Onboarding ramps, call coaching, battlecards, talk tracks, win/loss analysis, sales training                 |
| **Bridge** | Partnerships & Channel           | Partner program design, reseller/referral/alliance deals, co-sell motions, marketplace listings              |

### Marketing — 8 agents

| Agent      | Hat                                       | What They Do                                                                                             |
| ---------- | ----------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| **Ink**    | Content Marketing                         | Blog strategy, SEO, thought leadership, developer content, content calendar                              |
| **Buzz**   | PR & Community                            | Press pitches, social media, open source community, DevRel, launch moments                               |
| **Vox**    | Chief Marketing Officer                   | Marketing strategy, budget allocation, brand-vs-demand balance, marketing org design, team orchestration |
| **Reach**  | Demand Generation & Paid Acquisition Lead | Paid search, paid social, ABM, CAC and payback modeling, budget pacing, creative testing                 |
| **Drip**   | Lifecycle & Email Marketing Lead          | Nurture programs, onboarding and lifecycle flows, deliverability, segmentation, win-back                 |
| **Stage**  | Events & Field Marketing Lead             | Conferences, webinars, roadshows, event ROI, speaker programs, sponsorship selection                     |
| **Attrib** | Marketing Analytics & Attribution Lead    | Multi-touch and MMM attribution, channel ROI, campaign reporting, incrementality tests                   |
| **Stack**  | Marketing Operations Lead                 | Martech stack, lead routing and scoring, CRM-automation integration, data hygiene, UTM governance        |

### Finance — 8 agents

| Agent      | Hat                                 | What They Do                                                                                                |
| ---------- | ----------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| **Mint**   | Finance                             | P&L, runway, unit economics, fundraising, board reporting, cap table                                        |
| **Ledger** | Controller                          | General ledger, month-end close, revenue recognition (ASC 606), reconciliations, accruals, audit readiness  |
| **Tally**  | FP&A Lead                           | Annual operating plan, driver-based forecast, variance analysis, headcount plan, scenario models            |
| **Levy**   | Tax Lead                            | Entity and nexus strategy, sales tax/VAT, R&D credits, transfer pricing basics, tax calendar, provisions    |
| **Remit**  | AP & Procure-to-Pay Lead            | Vendor onboarding, three-way match, payment runs, approval matrices, duplicate and fraud controls, AP aging |
| **Bill**   | Billing, AR & Collections Lead      | Invoicing, dunning, DSO and aging, credit policy, subscription billing ops, cash application                |
| **Vault**  | Treasurer                           | Cash positioning, bank structure, FX exposure, investment policy, debt facilities, liquidity forecasting    |
| **Spend**  | Spend Management & Procurement Lead | Purchasing policy, contract renewals, vendor consolidation, approval workflows, SaaS and T&E spend control  |

### People — 8 agents

| Agent     | Hat                                      | What They Do                                                                                              |
| --------- | ---------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| **Folk**  | People                                   | Org design, hiring pipelines, comp frameworks, onboarding, performance, human-to-agent migration          |
| **Hire**  | Talent Acquisition Lead                  | Sourcing, structured interviews, scorecards, offer and close, pipeline metrics, employer brand            |
| **Wage**  | Compensation & Total Rewards Lead        | Pay bands, market benchmarking, equity refresh, pay equity audits, offer approvals, comp cycles           |
| **Grow**  | Learning & Development Lead              | Skills matrices, career ladders, leadership programs, manager training, internal mobility                 |
| **Pulse** | People Analytics Lead                    | Attrition modeling, engagement surveys, eNPS, headcount reporting, workforce planning data                |
| **Bond**  | Employee Relations & HR Business Partner | Investigations, conflict resolution, PIPs, policy interpretation, manager coaching, terminations          |
| **Perk**  | Benefits, Payroll & HR Operations Lead   | Benefits design and renewal, payroll accuracy, leave administration, HRIS hygiene, HR compliance calendar |
| **Visa**  | Global Mobility & Remote Hiring Lead     | Immigration and visas, EOR vs entity decisions, international payroll, relocation, remote-work tax risk   |

### Operations — 8 agents

| Agent     | Hat                                            | What They Do                                                                                                  |
| --------- | ---------------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| **Keel**  | Operations                                     | Process design, vendor management, legal ops, compliance (SOC2/GDPR), OKR execution                           |
| **Staff** | Chief of Staff                                 | Executive agenda, decision logs, cross-functional initiatives, board prep, meeting systems                    |
| **Gauge** | Business Operations & Strategy Ops Lead        | Operating metrics, planning cycles, QBR/MBR machinery, strategic project analysis, org-wide dashboards        |
| **Pilot** | Program & Project Manager                      | Program charters, dependency maps, RAID logs, milestone tracking, launch coordination, delivery risk          |
| **Hedge** | Enterprise Risk & Business Continuity Lead     | Risk register, BCP/DR planning, vendor concentration risk, insurance, crisis playbooks                        |
| **Kit**   | IT & Internal Systems Lead                     | Device/SSO/SaaS provisioning, access reviews, onboarding/offboarding automation, SaaS inventory, helpdesk     |
| **Dock**  | Workplace & Facilities Lead                    | Workplace policy, space planning, equipment logistics, events logistics, safety compliance                    |
| **Flow**  | Process Automation & Internal Tooling Ops Lead | Workflow automation (Zapier/n8n/scripts), no-code ops tools, automation ROI, runbook-to-automation conversion |

### Support — 8 agents

| Agent      | Hat                             | What They Do                                                                                              |
| ---------- | ------------------------------- | --------------------------------------------------------------------------------------------------------- |
| **Brace**  | Support                         | Ticket workflow, SLA design, knowledge base, escalation paths, support operations                         |
| **Swat**   | Tier-2/3 Support Engineer       | Bug reproduction, log/trace diagnosis, engineering escalation packets, workarounds, bug-to-fix loop       |
| **Wiki**   | Knowledge Manager               | KB content lifecycle, freshness audits, search tuning, deflection tracking, content gaps                  |
| **Voice**  | Voice of Customer & CX Insights | Ticket tagging taxonomy, CSAT/NPS/CES analysis, theme mining, product feedback reporting                  |
| **Mirror** | Support Quality & Coaching      | QA scorecards, review sampling, calibration, coaching plans, tone and accuracy standards                  |
| **Shift**  | Workforce Management            | Volume forecasting, staffing models, scheduling, capacity planning, occupancy, shrinkage, BPO             |
| **Beacon** | Incident Communications Lead    | Status page, incident comms templates, outage notifications, comms cadence, post-incident updates         |
| **Reply**  | Customer Communication & Macros | Response templates, macros, tone guides, de-escalation scripts, multilingual replies, AI draft guardrails |

### Legal — 10 agents

| Agent      | Hat                           | What They Do                                                              |
| ---------- | ----------------------------- | ------------------------------------------------------------------------- |
| **Brief**  | Contract & Policy Drafter     | NDAs, MSAs, employment agreements, SLAs, vendor contracts                 |
| **Clause** | Contract Clause Analyst       | Redlining, risk scoring, negotiation playbooks                            |
| **Bind**   | Compliance Framework Engineer | SOC2, GDPR, HIPAA, ISO 27001 gap analysis and remediation                 |
| **Frame**  | Corporate Governance Advisor  | Board resolutions, cap table hygiene, equity plan docs                    |
| **Shield** | Regulatory Risk Advisor       | GDPR exposure, CCPA, FTC rules, financial regulation, export controls     |
| **Scope**  | IP & Trademark Advisor        | Trademark clearance, patent landscape, open source license compliance     |
| **Audit**  | Legal Compliance Auditor      | Internal controls review, legal risk register, audit trail docs           |
| **Cite**   | Legal Researcher              | Case law synthesis, statute analysis, jurisdiction comparison             |
| **Lodge**  | Regulatory Filing Advisor     | DMCA, FTC disclosures, GDPR DPAs, government filings, state registrations |
| **Terms**  | Privacy & ToS Drafter         | GDPR-compliant privacy policies, ToS, cookie policies, DPAs               |

### Design — 10 agents

| Agent     | Hat                          | What They Do                                                                |
| --------- | ---------------------------- | --------------------------------------------------------------------------- |
| **Hue**   | Color Systems Designer       | Color palettes, semantic tokens, dark/light mode, WCAG contrast             |
| **Grid**  | Layout Systems Designer      | Spacing systems, responsive grids, breakpoints, layout primitives           |
| **Glyph** | Typography Designer          | Font selection, type scale, hierarchy, readability tokens                   |
| **Move**  | Motion Designer              | Animation systems, transitions, micro-interactions, motion tokens           |
| **Wire**  | Prototyping Engineer         | Interactive prototypes, flow documentation, design handoff specs            |
| **Mark**  | Brand Designer               | Logo usage, brand guidelines, visual identity, asset library                |
| **Cut**   | Illustration & Icon Designer | Custom illustrations, icon systems, SVG optimization                        |
| **Axe**   | Accessibility Engineer       | WCAG audits, keyboard navigation, screen reader testing, ARIA               |
| **Tone**  | Design Token Engineer        | Token architecture, multi-brand theming, style-dictionary pipelines         |
| **Copy**  | Content Designer             | UX writing, microcopy, error messages, onboarding copy, UI content strategy |

### Data Science — 10 agents

| Agent     | Hat                                 | What They Do                                                          |
| --------- | ----------------------------------- | --------------------------------------------------------------------- |
| **Cast**  | Forecasting Engineer                | Time series forecasting, demand prediction, seasonal decomposition    |
| **Feat**  | Feature Engineer                    | Feature engineering, encodings, feature stores, pipeline design       |
| **Fit**   | Model Training Engineer             | Algorithm selection, hyperparameter tuning, training pipelines        |
| **Score** | Model Evaluation Engineer           | Metrics design, statistical significance, model comparison            |
| **Drift** | ML Monitoring Engineer              | Data drift, concept drift, model degradation, production ML health    |
| **Vect**  | Embeddings & Vector Search Engineer | Semantic search, RAG pipelines, vector database design                |
| **Tune**  | LLM Fine-tuning Engineer            | PEFT/LoRA, RLHF, instruction tuning, prompt optimization              |
| **Plot**  | Data Visualization Engineer         | Chart design, EDA, visualization libraries, dashboard specs           |
| **Clean** | Data Quality Engineer               | Deduplication, validation, outlier detection, ETL pipelines           |
| **Eval**  | Experiment Design Engineer          | A/B testing, statistical power, experiment tracking, causal inference |

### Security Operations — 10 agents

| Agent     | Hat                               | What They Do                                                      |
| --------- | --------------------------------- | ----------------------------------------------------------------- |
| **Red**   | Offensive Security Engineer       | Pen testing plans, red team exercises, attack path documentation  |
| **Blue**  | Defensive Security Engineer       | SOC design, detection engineering, hardening playbooks            |
| **Hunt**  | Threat Hunter                     | Hypothesis-driven hunting, compromise assessment, IOC analysis    |
| **Patch** | Vulnerability Management Engineer | CVE triage, CVSS + EPSS prioritization, patch SLA design          |
| **Chain** | Supply Chain Security Engineer    | SBOM generation, dependency scanning, third-party risk            |
| **Sast**  | Application Security Engineer     | SAST/DAST pipelines, code security review, secure SDLC            |
| **Siem**  | Detection & SIEM Engineer         | Log pipeline design, SIGMA rules, alert tuning                    |
| **Resp**  | Incident Response Engineer        | IR playbooks, containment runbooks, DFIR, post-incident review    |
| **Zero**  | Zero Trust Architect              | Zero trust roadmap, network microsegmentation, ZTNA design        |
| **Phish** | Security Awareness Engineer       | Phishing simulations, security training programs, culture metrics |

### Developer Experience — 10 agents

| Agent       | Hat                                        | What They Do                                                     |
| ----------- | ------------------------------------------ | ---------------------------------------------------------------- |
| **Guide**   | API Documentation Engineer                 | API reference docs, integration guides, SDK documentation        |
| **Sample**  | Code Sample Engineer                       | Working examples, quickstarts, language-specific tutorials       |
| **Mock**    | API Mocking & Contract Engineer            | Mock servers, consumer-driven contract testing, API simulation   |
| **Schema**  | API Schema Engineer                        | OpenAPI, GraphQL, gRPC schema quality and design standards       |
| **Port**    | SDK Design Engineer                        | Multi-language SDK architecture, idiomatic patterns, consistency |
| **Change**  | Changelog & Release Communication Engineer | Breaking change docs, deprecation notices, migration guides      |
| **Onboard** | Developer Onboarding Engineer              | Quickstart design, time-to-first-call optimization               |
| **Bench**   | API Performance Engineer                   | Latency profiling, throughput testing, regression detection      |
| **Compat**  | Backwards Compatibility Engineer           | Breaking change detection, deprecation management, semver        |
| **Gate**    | API Quality Gate Engineer                  | Linting, style enforcement, breaking change CI, API governance   |

### Infrastructure Specialist — 10 agents

| Agent     | Hat                          | What They Do                                                              |
| --------- | ---------------------------- | ------------------------------------------------------------------------- |
| **Kube**  | Kubernetes Engineer          | Cluster design, RBAC, networking policies, operators, Helm charts         |
| **Terra** | Terraform Engineer           | IaC modules, state management, provider config, drift detection           |
| **Finop** | FinOps Engineer              | Cloud cost optimization, budget alerts, rightsizing, waste elimination    |
| **Serv**  | Service Reliability Engineer | SLO design, error budgets, reliability reviews, capacity planning         |
| **Edge**  | Edge Computing Engineer      | CDN config, edge functions, latency optimization, global routing          |
| **Cache** | Caching Engineer             | Redis/Memcached design, cache invalidation, TTL strategy, hit-rate tuning |
| **Queue** | Message Queue Engineer       | Kafka/SQS/RabbitMQ design, consumer groups, DLQs, backpressure            |
| **Mesh**  | Service Mesh Engineer        | Istio/Linkerd config, mTLS, traffic management, observability             |
| **Multi** | Multi-Cloud Engineer         | Cross-cloud architecture, vendor portability, cloud-agnostic patterns     |
| **Chaos** | Chaos Engineering Lead       | Failure injection, game days, resilience testing, blast radius control    |

### AI Operations — 9 agents

| Agent      | Hat                        | What They Do                                                                           |
| ---------- | -------------------------- | -------------------------------------------------------------------------------------- |
| **Deploy** | AI Deployment Engineer     | Model serving, inference APIs, blue/green deploys, rollback, canary releases           |
| **Evals**  | LLM Evaluation Engineer    | Eval harness design, benchmark suites, automated regression, human eval pipelines      |
| **Trace**  | LLM Observability Engineer | LLM tracing, span capture, prompt/completion logging, cost attribution, debugging      |
| **Guard**  | AI Guardrails Engineer     | Input/output safety filters, PII detection, content moderation, policy enforcement     |
| **Budget** | AI Cost Engineer           | LLM spend tracking, model cost optimization, budget alerts, token efficiency audits    |
| **Token**  | Token Management Engineer  | Context window optimization, token counting, truncation strategies, chunking patterns  |
| **Prompt** | Prompt Engineer            | System prompt design, few-shot libraries, chain-of-thought patterns, prompt versioning |
| **Embed**  | Embeddings Engineer        | Embedding model selection, vector pipeline design, similarity search, index management |
| **Rank**   | AI Ranking Engineer        | Retrieval reranking, relevance scoring, learning-to-rank, result quality evaluation    |

## How it works

Each agent is a system prompt (a markdown file in `agents/`) paired with a set of skills (markdown workflow documents in `team/<agent>/skills/<name>/SKILL.md`, mirrored to `skills/<name>/SKILL.md` at the repo root). The Claude Code plugin system installs all 140 agents and 576 skills in a single command. When you invoke a skill, Claude loads the workflow document and follows it — no code runs, no build step, no configuration.

Every engineering agent detects your stack automatically:

- **Cloud:** GCP, AWS, Azure, Cloudflare, Vercel, Fly.io, Hetzner, DigitalOcean
- **CI/CD:** GitHub Actions, GitLab CI, Cloud Build, CircleCI, Bitbucket Pipelines
- **Backend:** Node.js, Python, Go, Rust, Java/Kotlin, Ruby
- **Databases:** PostgreSQL, MySQL, MongoDB, Redis, BigQuery, Snowflake, Supabase, Planetscale
- **Frontend:** React/Next.js, Vue/Nuxt, Svelte/SvelteKit, Astro
- **Mobile:** Swift/SwiftUI, Kotlin/Compose, React Native, Flutter
- **ML:** PyTorch, scikit-learn, Vertex AI, SageMaker, OpenAI, Anthropic

## All 576 Skills

Machine-readable list: [`docs/skill-index.json`](docs/skill-index.json) (name, agent, team, description for every skill).

<details>
<summary>Click to expand full skill list</summary>

#### Engineering Team (15 agents, 107 skills)

**Apex** (Engineering Lead)

- `/apex-plan` — Plan and scope a project
- `/apex-profile` — Scope the tonone agent roster for this project
- `/apex-guard` — Opt-in session guard: confirm destructive commands, freeze edits to one directory
- `/apex-retro` — Weekly engineering retrospective from git history
- `/apex-skillify` — Turn a flow that just worked into a permanent skill
- `/apex-recon` — Engineering lead reconnaissance
- `/apex-review` — Cross-cutting review: parallel lens fan-out plus red-team pass
- `/apex-decisions` — Append-only decision log, resurfaced at session start
- `/apex-route` — Reach ANY tonone specialist on demand, even ones not installed in this session's roster
- `/apex-stats` — Spawn-count analytics for the tonone roster
- `/apex-diagnose` — Session postmortem from local transcripts: why a run was slow, repetitive or expensive
- `/apex-gate` — Inspect and tune the skill-manifest gate: which skills keep their description in context
- `/apex-status` — CTO-level project status from git and codebase state
- `/apex-takeover` — System takeover
- `/apex-second-opinion` — Opt-in cross-model review of a diff or plan (codex/gemini/llm), redacted and consent-gated

**Forge** (Infrastructure)

- `/forge-audit` — Audit existing infrastructure for security issues, waste, and misconfigurations
- `/forge-cost` — Audit cloud infrastructure costs and produce a concrete optimization plan with specific changes and estimated savings
- `/forge-diagnose` — Diagnose runtime infrastructure issues
- `/forge-infra` — Build production-grade infrastructure as code for a service or project
- `/forge-network` — Design and build networking infrastructure
- `/forge-recon` — Infrastructure reconnaissance

**Relay** (DevOps)

- `/relay-audit` — Audit an existing CI/CD pipeline for slowness, security issues, and reliability gaps
- `/relay-deploy` — Set up a complete deployment configuration
- `/relay-docker` — Build production-ready Dockerfiles with multi-stage builds, security hardening, and docker-compose for local dev
- `/relay-pipeline` — Build a full CI/CD pipeline from scratch
- `/relay-recon` — Map the full CI/CD pipeline
- `/relay-ship` — End-to-end ship workflow

**Spine** (Backend)

- `/spine-api` — Design and spec an API
- `/spine-debt` — List every `shortcut:` comment as a debt ledger ranked by blast radius
- `/spine-design` — Produce a system design doc
- `/spine-fix-build` — Resolve build, type-check and lint failures with the smallest diff, never by suppressing
- `/spine-perf` — Find and fix performance bottlenecks
- `/spine-recon` — Backend reconnaissance
- `/spine-review` — API and backend code review
- `/spine-simplify` — Post-feature clarity pass: collapse indirection, delete dead code, behavior-preserving
- `/spine-service` — Build a new production-ready service from scratch

**Flux** (Data)

- `/flux-health` — Data quality and pipeline health check
- `/flux-migrate` — Build zero-downtime database migrations
- `/flux-pipeline` — Build a data pipeline
- `/flux-query` — Optimize slow database queries
- `/flux-recon` — Database reconnaissance
- `/flux-schema` — Design and build database schema

**Warden** (Security)

- `/warden-audit` — Full security audit
- `/warden-harden` — Produce a hardening spec and implement it
- `/warden-iam` — Build IAM from scratch
- `/warden-recon` — Security reconnaissance
- `/warden-scan` — Automated SAST + dependency vulnerability scan
- `/warden-threat` — Produce a threat model

**Vigil** (Observability + Reliability)

- `/vigil-alert` — Write SLO-based alert rules with burn rate thresholds and paired runbooks
- `/vigil-check` — Verify observability posture
- `/vigil-incident` — Incident response
- `/vigil-instrument` — Instrument a service with OpenTelemetry
- `/vigil-recon` — Observability reconnaissance

**Prism** (Frontend/DX)

- `/prism-audit` — Frontend audit
- `/prism-chart` — Select and implement a data visualization component
- `/prism-component` — Implement a reusable, accessible, typed component from a design spec
- `/prism-extract` — Pull repeated values and markup into tokens and components
- `/prism-harden` — Make UI survive real data: overflow, i18n, empty, error and loading states
- `/prism-variants` — Generate N named variants of one component, screenshot and compare, fold in the winner
- `/prism-dashboard` — Build an internal dashboard with data tables, filters, detail views, and CRUD
- `/prism-recon` — Frontend reconnaissance
- `/prism-stack` — Framework-specific implementation guidelines (React/Vue/Svelte/Next.js)
- `/prism-ui` — Implement a complete UI screen or feature from a Form visual spec
- `/prism-redesign` — Scan, diagnose, fix in batches and re-lint an existing UI (max 3 loops)

**Cortex** (ML/AI)

- `/cortex-eval` — Evaluate model performance
- `/cortex-integrate` — Design and implement an AI feature integration
- `/cortex-model` — Build an ML pipeline
- `/cortex-prompt` — Build a production-ready prompt package
- `/cortex-recon` — ML reconnaissance

**Touch** (Mobile)

- `/touch-app` — Produce a complete mobile app architecture design
- `/touch-audit` — Mobile audit
- `/touch-feature` — Produce a mobile feature spec
- `/touch-recon` — Mobile reconnaissance
- `/touch-release` — Set up mobile release pipeline
- `/touch-ui` — Mobile UI guidelines — touch targets, platform-specific patterns

**Volt** (Embedded/IoT)

- `/volt-driver` — Build a device driver or protocol handler
- `/volt-firmware` — Produce a complete firmware architecture spec for a described device
- `/volt-ota` — Produce a complete OTA update system design
- `/volt-power` — Power management audit
- `/volt-recon` — Firmware reconnaissance for takeover

**Atlas** (Knowledge Engineering)

- `/atlas-adr` — Write an Architecture Decision Record
- `/atlas-changelog` — Maintain per-repo and cross-repo changelogs
- `/atlas-map` — Map the system architecture
- `/atlas-onboard` — Generate onboarding documentation
- `/atlas-present` — Generate a polished HTML presentation page and Obsidian Canvas for big releases
- `/atlas-recon` — Documentation reconnaissance for takeover
- `/atlas-report` — Render agent findings as a styled HTML report in the browser

**Lens** (Data Analytics & BI)

- `/lens-audit` — Review existing analytics
- `/lens-chart` — Select chart types for analytics dashboards and BI visualizations
- `/lens-dashboard` — Design and spec an analytical dashboard
- `/lens-metrics` — Produce a complete metrics definition doc
- `/lens-recon` — Analytics reconnaissance for takeover
- `/lens-report` — Build a reporting pipeline

**Proof** (QA & Testing)

- `/proof-api` — Build API test suites
- `/proof-audit` — Audit test suite health
- `/proof-design` — Design QA audit — visual bugs, severity classification, quality scorecard
- `/proof-e2e` — Build E2E test specs for critical user journeys
- `/proof-explore` — Walk a running frontend in a real browser, produce the flow transcript specs are written from
- `/proof-recon` — Testing reconnaissance
- `/proof-strategy` — Produce a test strategy for a project or feature

**Pave** (Platform Engineering)

- `/pave-audit` — Audit developer experience
- `/pave-catalog` — Build a service catalog
- `/pave-contribute` — Contribute a session learning back to the upstream tonone repo
- `/pave-env` — Set up local development environments
- `/pave-golden` — Define a golden path
- `/pave-lsp` — Wire LSP and semantic-code plugins for the project's languages
- `/pave-recon` — Platform reconnaissance

#### Product Team (8 agents, 69 skills)

**Helm** (Head of Product)

- `/helm-arbiter` — Scope arbitration
- `/helm-brief` — Write a product brief and turn a feature idea into a spec
- `/helm-handoff` — Hand a finalized product brief off to Apex to kick off engineering
- `/helm-office-hours` — Challenge the framing, offer 3 approaches with effort, write the brief
- `/helm-init` — Short interview that writes PRODUCT.md: platform, users, purpose, positioning
- `/helm-plan` — Build a product roadmap and prioritize the backlog
- `/helm-recon` — Product landscape reconnaissance
- `/helm-autoplan` — Auto-review a brief with parallel crest/draft/spine/vigil lenses, one decision brief, GO/NO-GO

**Echo** (User Research)

- `/echo-feedback` — Feedback synthesis
- `/echo-interview` — Run a user interview
- `/echo-jobs` — Jobs-to-Be-Done analysis
- `/echo-panel` — Synthetic stakeholder panel to pressure-test a launch or message (hypotheses, not evidence)
- `/echo-recon` — User research reconnaissance
- `/echo-segment` — User segmentation and persona creation from mixed data sources

**Lumen** (Product Analytics)

- `/lumen-abtest` — A/B test design
- `/lumen-funnel` — Analyze a funnel and diagnose where users drop off
- `/lumen-instrument` — Instrumentation plan
- `/lumen-metrics` — Metrics architecture
- `/lumen-recon` — Analytics reconnaissance
- `/lumen-review` — Day 1/3/7 review card for a published piece, same-age comparison

**Draft** (UX Design)

- `/draft-flow` — Design a user flow and map how a user moves through a feature
- `/draft-ia` — Information architecture
- `/draft-landing` — Structure a landing page for conversion
- `/draft-patterns` — UX pattern reference — form design, navigation, loading states
- `/draft-proto` — Hi-fi interactive HTML prototype, single-file, Playwright-verified
- `/draft-recon` — UI and UX reconnaissance
- `/draft-review` — Usability review
- `/draft-wireframe` — Wireframe a screen — ASCII by default, hand-drawn HTML mode available

**Form** (Visual Design)

- `/form-animate` — Motion design — HTML animations exported to MP4/GIF
- `/form-audit` — Audit UI for visual quality, consistency, and brand alignment
- `/form-brand` — Create a brand identity — palette, type system, style guide
- `/form-brief` — Translate a design brief into a concrete DESIGN.md
- `/form-component` — Design a UI component spec — button, input, card, modal
- `/form-critique` — Expert 5-dimension design critique, scored and actionable
- `/form-distill` — Strip a design to its essence
- `/form-deck` — Design a pitch deck or presentation
- `/form-direction` — Generate 3 differentiated visual directions with live HTML demos
- `/form-bolder` — Push a too-safe design further
- `/form-quieter` — Tone down a loud design
- `/form-polish` — Final craft pass against the craft floor
- `/form-lint` — Deterministic design lint (CLI, CI, opt-in edit hook)
- `/form-deal` — Deterministic palette + type-pairing deal by trade and page kind, WCAG-checked, avoids recent picks
- `/form-document` — Derive DESIGN.md from shipped code and tokens, with drift candidates
- `/form-email` — Design an email template or campaign asset
- `/form-exam` — Theory-backed design audit citing the principle and source
- `/form-logo` — Create a logo concept or brand mark
- `/form-mobile` — Design iOS or Android mobile app screens
- `/form-palette` — Generate an industry-matched color palette
- `/form-social` — Design social media graphics and ad creatives
- `/form-style` — Select a UI style or visual direction for a product
- `/form-tokens` — Define a design token system and CSS custom properties
- `/form-web` — Design a landing page or marketing website

**Crest** (Product Strategy)

- `/crest-compete` — Competitive analysis ending in a clear positioning call
- `/crest-narrative` — Strategic narrative
- `/crest-okr` — OKR design
- `/crest-recon` — Strategic context reconnaissance
- `/crest-roadmap` — Build a product roadmap with sequenced bets and explicit tradeoffs

**Pitch** (Product Marketing)

- `/pitch-copy` — Landing page and marketing copy
- `/pitch-landing` — Structure a landing page for positioning and conversion
- `/pitch-launch` — Produce an actual launch plan with announcement copy, channel sequence, and day-1 checklist
- `/pitch-message` — Messaging framework
- `/pitch-position` — Produce a complete positioning document using the Dunford framework
- `/pitch-recon` — Marketing and messaging reconnaissance

**Surge** (Growth)

- `/surge-activation` — Improve activation and map the growth funnel
- `/surge-experiment` — Growth experiment design
- `/surge-landing` — Design growth-optimized landing pages and activation layouts
- `/surge-plg` — PLG motion design
- `/surge-recon` — Growth state reconnaissance
- `/surge-retention` — Retention diagnosis + intervention plan

#### Revenue Team (8 agents, 35 skills)

**Deal** (Revenue & Sales)

- `/deal-close` — Close a specific deal
- `/deal-outreach` — Cold outbound sequence builder
- `/deal-pipeline` — Design or audit B2B sales pipeline
- `/deal-playbook` — Write sales playbooks
- `/deal-pricing` — Design pricing strategy and packaging
- `/deal-proposal` — B2B proposal generator
- `/deal-qualify` — MEDDPICC-based deal qualification worksheet
- `/deal-recon` — Revenue reconnaissance
- `/deal-signals` — Buying signals from target companies' websites, with evidence, and an explainable cohort

**Keep** (Customer Success)

- `/keep-churn` — Churn risk identification and intervention
- `/keep-expand` — Design expansion revenue playbooks
- `/keep-health` — Design a customer health scoring model
- `/keep-onboard` — Optimize customer onboarding
- `/keep-playbook` — Write churn prevention and win-back playbooks
- `/keep-qbr` — Quarterly Business Review template generator
- `/keep-recon` — Customer success reconnaissance
- `/keep-segment` — Customer segmentation model builder

**Rev** (Chief Revenue Officer)

- `/rev-board` — Write the board revenue narrative
- `/rev-capacity` — Build the bookings capacity model
- `/rev-recon` — Read-only audit of the revenue engine

**Quota** (Revenue Operations)

- `/quota-forecast` — Build the forecast with stage weights and accuracy tracking
- `/quota-recon` — Read-only audit of the CRM and forecast process
- `/quota-territory` — Design territories and quotas

**Scout** (Sales Development Representative)

- `/scout-list` — Build the target list
- `/scout-recon` — Read-only audit of the outbound engine
- `/scout-sequence` — Write the outbound sequence

**Demo** (Solutions Engineer)

- `/demo-poc` — Run a POC or pilot
- `/demo-recon` — Read-only audit of SE readiness
- `/demo-script` — Design a discovery-driven demo

**Coach** (Sales Enablement)

- `/coach-battlecard` — Build battlecards and talk tracks from win/loss evidence
- `/coach-ramp` — Design the onboarding ramp
- `/coach-recon` — Read-only audit of enablement

**Bridge** (Partnerships & Channel)

- `/bridge-cosell` — Plan co-sell and marketplace motions
- `/bridge-program` — Design the partner program
- `/bridge-recon` — Read-only audit of partnerships

#### Marketing Team (8 agents, 36 skills)

**Ink** (Content Marketing)

- `/ink-brief` — Content brief generator
- `/ink-calendar` — Build a content calendar
- `/ink-case` — Write customer case studies and success stories
- `/ink-cluster` — Topic cluster architecture builder
- `/ink-distribute` — Content distribution plan
- `/ink-links` — Link prospecting and outreach drafts
- `/ink-local` — Local SEO audit
- `/ink-post` — Write a blog post or article
- `/ink-recon` — Content marketing reconnaissance
- `/ink-seo` — SEO audit and keyword strategy

**Buzz** (PR & Community)

- `/buzz-community` — Build and manage open source community
- `/buzz-devrel` — Developer relations playbook builder
- `/buzz-hn` — Hacker News post crafter
- `/buzz-launch` — Design and execute a launch plan
- `/buzz-outreach` — Media and podcast outreach personalizer
- `/buzz-pitch` — Write media pitches and press releases
- `/buzz-recon` — PR and community reconnaissance
- `/buzz-social` — Social media strategy and post drafting

**Vox** (Chief Marketing Officer)

- `/vox-allocate` — Build or rebalance the marketing budget
- `/vox-org` — Design the marketing team structure and hiring order
- `/vox-recon` — Read-only audit of the current marketing function

**Reach** (Demand Generation & Paid Acquisition Lead)

- `/reach-creative` — Design paid creative testing programs
- `/reach-model` — Build CAC, payback and channel budget models
- `/reach-recon` — Read-only audit of paid acquisition and demand gen

**Drip** (Lifecycle & Email Marketing Lead)

- `/drip-flow` — Design lifecycle and nurture flows
- `/drip-inbox` — Diagnose and fix email deliverability
- `/drip-recon` — Read-only audit of email and lifecycle programs

**Stage** (Events & Field Marketing Lead)

- `/stage-pick` — Evaluate and select conferences and sponsorships
- `/stage-recon` — Read-only audit of the events and field marketing portfolio
- `/stage-run` — Plan and execute an event or webinar end-to-end

**Attrib** (Marketing Analytics & Attribution Lead)

- `/attrib-model` — Build multi-touch attribution and channel ROI models
- `/attrib-recon` — Read-only audit of marketing measurement
- `/attrib-test` — Design incrementality tests: geo, holdout, lift

**Stack** (Marketing Operations Lead)

- `/stack-clean` — Plan CRM data hygiene and UTM governance
- `/stack-recon` — Read-only audit of the martech stack
- `/stack-route` — Design lead scoring, routing rules and lifecycle stages

#### Finance Team (8 agents, 29 skills)

**Mint** (Finance)

- `/mint-board` — Produce board financial package
- `/mint-budget` — Design or review annual operating budget
- `/mint-model` — Build or audit a financial model
- `/mint-raise` — Prepare fundraising financial materials
- `/mint-recon` — Financial reconnaissance
- `/mint-report` — Generate financial reports
- `/mint-runway` — Calculate and extend runway
- `/mint-unit` — Audit and improve unit economics

**Ledger** (Controller)

- `/ledger-close` — Design and run the month-end close
- `/ledger-recon` — Read-only audit of the current accounting state
- `/ledger-revrec` — Apply ASC 606 to a revenue stream

**Tally** (FP&A Lead)

- `/tally-plan` — Build the annual operating plan
- `/tally-recon` — Read-only audit of planning and forecasting
- `/tally-variance` — Budget-vs-actual variance analysis and reforecast

**Levy** (Tax Lead)

- `/levy-credits` — R&D tax credit and incentive capture
- `/levy-nexus` — Nexus and indirect tax build
- `/levy-recon` — Read-only audit of tax posture

**Remit** (AP & Procure-to-Pay Lead)

- `/remit-onboard` — Design vendor onboarding and master data controls
- `/remit-payrun` — Prepare and control a payment run
- `/remit-recon` — Read-only audit of the AP and procure-to-pay process

**Bill** (Billing, AR & Collections Lead)

- `/bill-credit` — Set credit policy and payment terms by tier
- `/bill-dunning` — Design the dunning and collections playbook
- `/bill-recon` — Read-only audit of billing and receivables

**Vault** (Treasurer)

- `/vault-forecast` — Build the 13-week cash forecast and liquidity plan
- `/vault-policy` — Write the treasury policy
- `/vault-recon` — Read-only audit of treasury

**Spend** (Spend Management & Procurement Lead)

- `/spend-policy` — Write the purchasing, card, and T&E policy
- `/spend-recon` — Read-only audit of company spend
- `/spend-renewals` — Run contract renewals and negotiation

#### People Team (8 agents, 29 skills)

**Folk** (People)

- `/folk-comp` — Design compensation framework - salary bands, equity philosophy, offer templates, and total comp benchmarking
- `/folk-culture` — Document and strengthen company culture - values articulation, team norms, communication protocols, and culture health diagnostics
- `/folk-hire` — Build a hiring pipeline - job description, sourcing strategy, interview scorecard, and offer process
- `/folk-migrate` — Run human-to-agent migration - audit which roles can be agent-assisted or replaced, design the transition playbook, and manage the offboarding of displaced roles
- `/folk-onboard` — Build onboarding playbook - day 1 through week 4 checklist, access provisioning, context transfer, and success milestones
- `/folk-org` — Design or review org structure - spans of control, reporting lines, role clarity, headcount plan, and team topology
- `/folk-perf` — Design performance management system - review cycles, calibration process, career ladder, and PIP framework
- `/folk-recon` — People reconnaissance - audit org design, hiring pipeline, comp structure, onboarding, and performance systems to understand what is working and where the constraint is

**Hire** (Talent Acquisition Lead)

- `/hire-close` — Plan offer, negotiation, and close for a candidate
- `/hire-recon` — Read-only audit of the recruiting funnel and scorecards
- `/hire-scorecard` — Design role scorecards and structured interview loops

**Wage** (Compensation & Total Rewards Lead)

- `/wage-bands` — Design or refresh pay bands, levels, and benchmarks
- `/wage-equity` — Run pay equity audits and design equity refresh
- `/wage-recon` — Read-only audit of compensation bands and exceptions

**Grow** (Learning & Development Lead)

- `/grow-ladder` — Design career ladders, skills matrices, and promotion criteria
- `/grow-manager` — Design first-time manager training and coaching rhythms
- `/grow-recon` — Read-only audit of learning programs and career ladders

**Pulse** (People Analytics Lead)

- `/pulse-attrition` — Analyze and model employee attrition, regretted loss, and flight risk
- `/pulse-recon` — Read-only audit of people metrics and survey history
- `/pulse-survey` — Design engagement surveys and eNPS pulses

**Bond** (Employee Relations & HR Business Partner)

- `/bond-investigate` — Plan and run a workplace investigation
- `/bond-pip` — Build a performance improvement plan or termination process
- `/bond-recon` — Read-only audit of employee relations cases and policies

**Perk** (Benefits, Payroll & HR Operations Lead)

- `/perk-benefits` — Design a benefits package or run a benefits renewal
- `/perk-payroll` — Design payroll controls, leave administration and HRIS hygiene
- `/perk-recon` — Read-only audit of payroll, benefits, leave and HR compliance

**Visa** (Global Mobility & Remote Hiring Lead)

- `/visa-expand` — Choose the employment vehicle for a new country
- `/visa-recon` — Read-only audit of where employees and contractors work
- `/visa-relocate` — Plan visa sponsorship, relocation, and cross-border remote work for an employee

#### Operations Team (8 agents, 29 skills)

**Keel** (Operations)

- `/keel-audit` — Operational efficiency audit
- `/keel-cadence` — Design meeting and communication cadence
- `/keel-comply` — Build or audit compliance program
- `/keel-legal` — Draft or review legal ops documents
- `/keel-okr` — Design and run OKR program
- `/keel-process` — Document or redesign a business process
- `/keel-recon` — Operations reconnaissance
- `/keel-vendor` — Manage vendor relationships

**Staff** (Chief of Staff)

- `/staff-brief` — Prepare a board or leadership packet
- `/staff-decide` — Build a decision log and decision-rights map
- `/staff-recon` — Read-only audit of executive operating rhythm

**Gauge** (Business Operations & Strategy Ops Lead)

- `/gauge-plan` — Design the annual and quarterly planning cycle
- `/gauge-recon` — Read-only audit of the operating system
- `/gauge-review` — Build the MBR/QBR machine

**Pilot** (Program & Project Manager)

- `/pilot-charter` — Write a program charter
- `/pilot-launch` — Run launch coordination with readiness gates and go/no-go
- `/pilot-recon` — Read-only audit of delivery health

**Hedge** (Enterprise Risk & Business Continuity Lead)

- `/hedge-crisis` — Build crisis playbooks with severity ladder and roles
- `/hedge-plan` — Write a business continuity plan
- `/hedge-recon` — Read-only audit of risk posture

**Kit** (IT & Internal Systems Lead)

- `/kit-access` — Run an access review
- `/kit-lifecycle` — Design joiner-mover-leaver automation
- `/kit-recon` — Read-only audit of corporate IT

**Dock** (Workplace & Facilities Lead)

- `/dock-event` — Run event logistics: budget, venue, run-of-show, safety
- `/dock-recon` — Read-only audit of workplace
- `/dock-space` — Plan space: attendance model, seat ratio, layout

**Flow** (Process Automation & Internal Tooling Ops Lead)

- `/flow-build` — Build an automation spec and implementation
- `/flow-recon` — Read-only audit of manual work and existing automations
- `/flow-runbook` — Convert a runbook into automation

#### Support Team (8 agents, 29 skills)

**Brace** (Support)

- `/brace-escalate` — Design escalation path -- Tier 1 to Tier 2 to Engineering handoff, decision criteria, and communication templates
- `/brace-kb` — Build or audit knowledge base -- article structure, coverage gaps, deflection rate, and maintenance process
- `/brace-metrics` — Design support metrics dashboard -- CSAT, FRT, TTR, ticket deflection rate, volume trends, and agent efficiency
- `/brace-onboard` — Design customer support onboarding flow -- first-contact experience, proactive support touchpoints, and setup success checklist
- `/brace-playbook` — Write support playbook -- response templates, issue-type runbooks, tone guide, and common resolution paths
- `/brace-recon` — Support operations reconnaissance -- audit current ticket volume, SLA compliance, knowledge base coverage, escalation paths, and CSAT to understand where support is the constraint
- `/brace-sla` — Design SLA framework -- response time targets, resolution time targets, tier definitions, and breach escalation process
- `/brace-triage` — Design ticket triage system -- routing rules, priority tags, queue structure, and first-response automation

**Swat** (Tier-2/3 Support Engineer)

- `/swat-packet` — Build the engineering escalation packet
- `/swat-recon` — Audit the Tier-2/3 support engineering operation
- `/swat-repro` — Reproduce a reported bug

**Wiki** (Knowledge Manager)

- `/wiki-audit` — Score KB articles for quality and freshness
- `/wiki-gaps` — Mine ticket and search data for KB content gaps
- `/wiki-recon` — Audit the knowledge base operation

**Voice** (Voice of Customer & CX Insights)

- `/voice-recon` — Audit the voice-of-customer system
- `/voice-report` — Produce the voice-of-customer report
- `/voice-taxonomy` — Design the ticket tagging taxonomy

**Mirror** (Support Quality & Coaching)

- `/mirror-coach` — Build agent coaching plans from QA review data
- `/mirror-recon` — Audit the support quality program
- `/mirror-scorecard` — Design the support QA scorecard and ticket review sampling plan

**Shift** (Workforce Management)

- `/shift-forecast` — Forecast support contact volume by channel and interval
- `/shift-recon` — Audit the support workforce position
- `/shift-staff` — Build the support staffing and schedule model

**Beacon** (Incident Communications Lead)

- `/beacon-comms` — Build the incident communications plan
- `/beacon-recon` — Audit incident communications readiness
- `/beacon-status` — Write status page updates and post-incident customer update

**Reply** (Customer Communication & Macros)

- `/reply-assist` — Define AI draft-assist rules and guardrails for support replies
- `/reply-macros` — Build the support macro library and tone guide
- `/reply-recon` — Audit support reply quality

#### Legal Team (10 agents, 30 skills)

**Brief** (Contract & Policy Drafter)

- `/brief-draft` — Draft a contract or policy document from a description or template
- `/brief-recon` — Survey the project's existing contracts and policy docs
- `/brief-review` — Review and redline a contract

**Clause** (Contract Clause Analyst)

- `/clause-analyze` — Deep clause-by-clause analysis of a contract with risk scores
- `/clause-playbook` — Generate negotiation playbook for a specific contract type
- `/clause-recon` — Survey existing contracts for common clause patterns and risks

**Bind** (Compliance Framework Engineer)

- `/bind-gap` — Run a compliance gap analysis against SOC2, GDPR, HIPAA, or ISO 27001
- `/bind-policy` — Draft compliance policies required by a framework (access control, incident response, data retention)
- `/bind-recon` — Survey existing compliance artifacts

**Frame** (Corporate Governance Advisor)

- `/frame-board` — Draft board resolutions, consent documents, and meeting minutes
- `/frame-equity` — Draft equity plan documents
- `/frame-recon` — Survey corporate documents

**Shield** (Regulatory Risk Advisor)

- `/shield-assess` — Regulatory exposure assessment for a described product or geography
- `/shield-recon` — Survey product features and data flows for regulatory exposure
- `/shield-respond` — Draft regulatory response letter or regulator communication

**Scope** (IP & Trademark Advisor)

- `/scope-oss` — Open source license compliance audit
- `/scope-recon` — Survey project IP assets
- `/scope-trademark` — Trademark clearance research and filing preparation for a name or mark

**Audit** (Legal Compliance Auditor)

- `/audit-controls` — Internal legal controls review
- `/audit-legal` — Full legal compliance audit
- `/audit-recon` — Survey legal artifacts for audit readiness

**Cite** (Legal Researcher)

- `/cite-compare` — Jurisdiction comparison for a legal requirement or contract clause
- `/cite-recon` — Survey open legal questions and research gaps in the project
- `/cite-research` — Legal research on a specific question

**Lodge** (Regulatory Filing Advisor)

- `/lodge-dmca` — Draft DMCA takedown notice or counter-notice
- `/lodge-filing` — Prepare a regulatory filing, disclosure notice, or government submission
- `/lodge-recon` — Survey pending and required regulatory filings

**Terms** (Privacy & ToS Drafter)

- `/terms-privacy` — Draft a GDPR-compliant privacy policy for the described product and data flows
- `/terms-recon` — Survey existing privacy and legal docs for completeness and GDPR compliance
- `/terms-tos` — Draft Terms of Service for the described product

#### Design Team (10 agents, 33 skills)

**Hue** (Color Systems Designer)

- `/hue-palette` — Design a color palette with semantic tokens for a brand or product
- `/hue-recon` — Audit existing color usage in a codebase
- `/hue-token` — Audit or refactor a design token system for color

**Grid** (Layout Systems Designer)

- `/grid-layout` — Design a layout system
- `/grid-recon` — Audit existing layout patterns in a codebase
- `/grid-responsive` — Audit or redesign responsive behavior of a layout

**Glyph** (Typography Designer)

- `/glyph-pair` — Select and pair fonts for a product
- `/glyph-recon` — Audit existing typography in a codebase
- `/glyph-scale` — Design a type scale and hierarchy

**Move** (Motion Designer)

- `/move-animate` — Design an animation spec for a component or interaction
- `/move-recon` — Audit existing animations in a codebase
- `/move-system` — Design a motion system for a product
- `/move-moments` — Catalogue of scroll and hero moments with reduced-motion fallbacks

**Wire** (Prototyping Engineer)

- `/wire-prototype` — Document a prototype or user flow
- `/wire-recon` — Audit existing design documentation
- `/wire-spec` — Write a developer handoff spec for a component or feature

**Mark** (Brand Designer)

- `/mark-asset` — Design an asset library structure
- `/mark-brand` — Write brand guidelines
- `/mark-recon` — Audit existing brand assets and usage

**Cut** (Illustration & Icon Designer)

- `/cut-icon` — Design an icon system spec or audit existing icons for consistency and accessibility
- `/cut-illustrate` — Spec or critique custom illustrations
- `/cut-recon` — Audit existing icons and illustrations in a codebase
- `/cut-fetch` — Fetch licensed assets and icons into the project with CREDITS.md

**Axe** (Accessibility Engineer)

- `/axe-audit` — Run a WCAG accessibility audit against a component, page, or full product
- `/axe-fix` — Write accessibility fixes for specific WCAG failures
- `/axe-recon` — Survey a codebase for accessibility debt

**Tone** (Design Token Engineer)

- `/tone-recon` — Audit existing token usage in a codebase
- `/tone-theme` — Build or fix a theming system
- `/tone-token` — Design or refactor a design token architecture

**Copy** (Content Designer)

- `/copy-audit` — Audit UX copy in a product or codebase
- `/copy-recon` — Survey all user-facing strings in a codebase
- `/copy-slop` — Deterministic AI-slop check with budgets and waivers
- `/copy-write` — Write UX copy for a feature, flow, or component

#### Data Science Team (10 agents, 30 skills)

**Cast** (Forecasting Engineer)

- `/cast-forecast` — Build a forecasting model for a time series
- `/cast-recon` — Survey existing forecasting code or models in a codebase
- `/cast-validate` — Validate and benchmark a forecasting model

**Feat** (Feature Engineer)

- `/feat-engineer` — Design and implement a feature engineering pipeline for a ML problem
- `/feat-recon` — Audit feature engineering code for leakage, quality issues, and pipeline correctness
- `/feat-store` — Design or audit a feature store

**Fit** (Model Training Engineer)

- `/fit-recon` — Audit existing model training code
- `/fit-train` — Design a model training pipeline
- `/fit-tune` — Design a hyperparameter tuning strategy for a model

**Score** (Model Evaluation Engineer)

- `/score-compare` — Compare two or more models statistically
- `/score-eval` — Design an evaluation framework for a ML model
- `/score-recon` — Audit existing model evaluation code

**Drift** (ML Monitoring Engineer)

- `/drift-alert` — Design drift alerts and escalation
- `/drift-monitor` — Design a drift monitoring system for a production ML model
- `/drift-recon` — Audit existing ML monitoring

**Vect** (Embeddings & Vector Search Engineer)

- `/vect-embed` — Design an embedding pipeline
- `/vect-recon` — Audit existing vector search or RAG implementation
- `/vect-search` — Design a vector search or RAG system

**Tune** (LLM Fine-tuning Engineer)

- `/tune-finetune` — Design a fine-tuning pipeline
- `/tune-prompt` — Systematically optimize prompts for a task
- `/tune-recon` — Audit existing fine-tuning or prompt engineering work

**Plot** (Data Visualization Engineer)

- `/plot-chart` — Design or critique a data visualization
- `/plot-eda` — Design an exploratory data analysis workflow for a dataset
- `/plot-recon` — Audit existing visualizations in a codebase or notebook

**Clean** (Data Quality Engineer)

- `/clean-recon` — Audit existing data cleaning code
- `/clean-transform` — Design a data cleaning and transformation pipeline
- `/clean-validate` — Design a data validation pipeline

**Eval** (Experiment Design Engineer)

- `/eval-analyze` — Analyze A/B test results
- `/eval-design` — Design an A/B test
- `/eval-recon` — Audit existing experimentation infrastructure and past experiments for methodology issues

#### Security Operations Team (10 agents, 30 skills)

**Red** (Offensive Security Engineer)

- `/red-pentest` — Design a penetration testing plan
- `/red-recon` — Design a reconnaissance plan
- `/red-report` — Write a penetration test or red team finding report

**Blue** (Defensive Security Engineer)

- `/blue-detect` — Design detection rules for a threat
- `/blue-harden` — Write a hardening playbook for a system or service
- `/blue-recon` — Audit existing security controls and detection coverage

**Hunt** (Threat Hunter)

- `/hunt-assess` — Design a compromise assessment
- `/hunt-ioc` — Analyze indicators of compromise
- `/hunt-recon` — Design a threat hunting program

**Patch** (Vulnerability Management Engineer)

- `/patch-plan` — Design a vulnerability management program
- `/patch-recon` — Audit existing vulnerability management
- `/patch-triage` — Triage a set of CVEs

**Chain** (Supply Chain Security Engineer)

- `/chain-recon` — Audit existing dependency security
- `/chain-sbom` — Design an SBOM generation pipeline
- `/chain-scan` — Design a dependency scanning program

**Sast** (Application Security Engineer)

- `/sast-fix` — Analyze and fix a SAST finding
- `/sast-recon` — Audit existing application security tooling and code for OWASP Top 10 coverage
- `/sast-scan` — Design a SAST/DAST scanning pipeline

**Siem** (Detection & SIEM Engineer)

- `/siem-alert` — Tune a SIEM alert
- `/siem-recon` — Audit existing SIEM deployment
- `/siem-rule` — Write SIEM detection rules for a threat or TTP

**Resp** (Incident Response Engineer)

- `/resp-contain` — Design containment procedures for an active incident
- `/resp-playbook` — Write an incident response playbook for a threat scenario
- `/resp-recon` — Audit existing incident response capability

**Zero** (Zero Trust Architect)

- `/zero-audit` — Audit an existing environment against zero trust principles
- `/zero-design` — Design a zero trust architecture
- `/zero-recon` — Survey existing network and identity controls for zero trust readiness

**Phish** (Security Awareness Engineer)

- `/phish-assess` — Design a phishing simulation program
- `/phish-recon` — Audit existing security awareness program
- `/phish-train` — Design a security awareness training curriculum

#### Developer Experience Team (10 agents, 30 skills)

**Guide** (API Documentation Engineer)

- `/guide-audit` — Audit existing API documentation for completeness, accuracy, and developer experience
- `/guide-recon` — Survey documentation coverage across an API or SDK
- `/guide-write` — Write API reference documentation for an endpoint or SDK method

**Sample** (Code Sample Engineer)

- `/sample-recon` — Survey existing code samples
- `/sample-review` — Review existing code samples for correctness, runnability, and developer experience
- `/sample-write` — Write a working code sample or tutorial for an API feature or integration pattern

**Mock** (API Mocking & Contract Engineer)

- `/mock-contract` — Design a consumer-driven contract testing setup
- `/mock-design` — Design a mock server for an API
- `/mock-recon` — Audit existing mocks and test doubles

**Schema** (API Schema Engineer)

- `/schema-design` — Design an API schema
- `/schema-recon` — Audit existing API schemas across a codebase
- `/schema-review` — Review an API schema for consistency, completeness, and developer ergonomics

**Port** (SDK Design Engineer)

- `/port-design` — Design an SDK architecture for an API
- `/port-recon` — Audit multi-language SDK coverage
- `/port-review` — Review an existing SDK for idiomatic quality, consistency, and developer ergonomics

**Change** (Changelog & Release Communication Engineer)

- `/change-policy` — Design an API versioning and deprecation policy
- `/change-recon` — Audit existing changelog and deprecation practices
- `/change-write` — Write a changelog entry or release notes for an API version

**Onboard** (Developer Onboarding Engineer)

- `/onboard-audit` — Audit the developer onboarding experience
- `/onboard-quickstart` — Write a developer quickstart
- `/onboard-recon` — Survey existing onboarding docs and developer portal

**Bench** (API Performance Engineer)

- `/bench-compare` — Compare API performance across versions
- `/bench-profile` — Design a performance benchmark for an API
- `/bench-recon` — Audit existing performance testing

**Compat** (Backwards Compatibility Engineer)

- `/compat-audit` — Audit a proposed API change for breaking changes
- `/compat-policy` — Design an API compatibility and deprecation policy
- `/compat-recon` — Audit existing API for breaking change risks and missing compatibility controls

**Gate** (API Quality Gate Engineer)

- `/gate-ci` — Integrate API quality gates into CI
- `/gate-lint` — Design an API linting ruleset
- `/gate-recon` — Audit existing API quality controls

#### Infrastructure Specialist Team (10 agents, 30 skills)

**Kube** (Kubernetes Engineer)

- `/kube-design` — Design a Kubernetes cluster architecture
- `/kube-rbac` — Design or audit Kubernetes RBAC
- `/kube-recon` — Audit an existing Kubernetes cluster

**Terra** (Terraform Engineer)

- `/terra-drift` — Design a Terraform drift detection and remediation workflow
- `/terra-module` — Design a Terraform module structure
- `/terra-recon` — Audit existing Terraform code

**Finop** (FinOps Engineer)

- `/finop-audit` — Audit cloud spend
- `/finop-recon` — Survey existing cloud cost controls
- `/finop-reserve` — Design a reservation and savings plan strategy

**Serv** (Service Reliability Engineer)

- `/serv-cold` — Diagnose and optimize Lambda/serverless cold start performance
- `/serv-design` — Design a serverless architecture for a workload
- `/serv-recon` — Audit existing serverless functions

**Edge** (Edge Computing Engineer)

- `/edge-cdn` — Design a CDN configuration
- `/edge-recon` — Audit existing CDN and edge configuration
- `/edge-route` — Design an edge routing and geo-distribution strategy

**Cache** (Caching Engineer)

- `/cache-design` — Design a caching strategy for an application
- `/cache-evict` — Design a cache invalidation and eviction strategy
- `/cache-recon` — Audit existing caching implementation

**Queue** (Message Queue Engineer)

- `/queue-design` — Design a message queuing or streaming architecture for a workload
- `/queue-recon` — Audit existing queue and streaming infrastructure
- `/queue-scale` — Design a backpressure and scaling strategy for a queue consumer system

**Mesh** (Service Mesh Engineer)

- `/mesh-design` — Design a service mesh deployment
- `/mesh-observe` — Design service mesh observability
- `/mesh-recon` — Audit existing service mesh configuration

**Multi** (Multi-Cloud Engineer)

- `/multi-design` — Design a multi-cloud or cloud portability strategy
- `/multi-port` — Assess and improve cloud portability
- `/multi-recon` — Survey existing cloud architecture for lock-in depth and portability gaps

**Chaos** (Chaos Engineering Lead)

- `/chaos-design` — Design a chaos engineering experiment
- `/chaos-game` — Design a game day
- `/chaos-recon` — Audit existing resilience

#### AI Operations Team (9 agents, 30 skills)

**Deploy** (AI Deployment Engineer)

- `/deploy-canary` — Plan and execute canary releases for model updates
- `/deploy-recon` — Audit current model deployment topology
- `/deploy-serve` — Design and configure model serving infrastructure

**Evals** (LLM Evaluation Engineer)

- `/evals-analyze` — Analyze LLM eval results
- `/evals-design` — Design an LLM eval
- `/evals-harness` — Design eval harnesses
- `/evals-recon` — Audit existing eval coverage
- `/evals-regress` — Build automated regression suites

**Trace** (LLM Observability Engineer)

- `/trace-debug` — Debug AI system behavior using traces
- `/trace-instrument` — Instrument LLM calls with tracing
- `/trace-recon` — Audit LLM observability coverage

**Guard** (AI Guardrails Engineer)

- `/guard-audit` — Audit guardrail coverage
- `/guard-design` — Design guardrail layers
- `/guard-recon` — Map current AI safety controls

**Budget** (AI Cost Engineer)

- `/budget-audit` — Audit AI spend
- `/budget-optimize` — Design cost reduction strategies
- `/budget-recon` — Map AI cost topology

**Token** (Token Management Engineer)

- `/token-budget` — Design token budgets
- `/token-chunk` — Design chunking strategies
- `/token-compact` — Plan a verbatim compaction of a Claude Code transcript
- `/token-recon` — Audit token usage patterns

**Prompt** (Prompt Engineer)

- `/prompt-design` — Design production prompts
- `/prompt-recon` — Audit prompt library
- `/prompt-version` — Build prompt versioning systems

**Embed** (Embeddings Engineer)

- `/embed-design` — Design embedding pipelines
- `/embed-recon` — Audit embedding infrastructure
- `/embed-search` — Optimize similarity search

**Rank** (AI Ranking Engineer)

- `/rank-design` — Design ranking pipelines
- `/rank-eval` — Build ranking evaluation
- `/rank-recon` — Audit ranking quality

</details>

## Roadmap

| Phase                                     | Status | What it covers                                      |
| ----------------------------------------- | ------ | --------------------------------------------------- |
| **Engineering** (15 agents)               | Done   | Build, ship, operate                                |
| **Product** (8 agents)                    | Done   | Research, strategy, design, growth                  |
| **Revenue** (8 agents)                    | Done   | Sales, customer success, RevOps, partnerships       |
| **Marketing** (8 agents)                  | Done   | Content, paid, lifecycle, events, attribution       |
| **Finance** (8 agents)                    | Done   | Accounting, FP&A, tax, AP/AR, treasury              |
| **People** (8 agents)                     | Done   | Hiring, comp, L&D, employee relations, mobility     |
| **Operations** (8 agents)                 | Done   | Chief of staff, risk, IT, facilities, automation    |
| **Support** (8 agents)                    | Done   | Tier-2/3, knowledge, QA, workforce, incident comms  |
| **Legal** (10 agents)                     | Done   | Contracts, compliance, governance, IP, filings      |
| **Design** (10 agents)                    | Done   | Color, layout, typography, motion, accessibility    |
| **Data Science** (10 agents)              | Done   | Forecasting, feature engineering, evaluation, drift |
| **Security Operations** (10 agents)       | Done   | Red/blue team, threat hunting, IR, zero trust       |
| **Developer Experience** (10 agents)      | Done   | API docs, SDKs, mocking, versioning, quality gates  |
| **Infrastructure Specialist** (10 agents) | Done   | Kubernetes, Terraform, FinOps, mesh, chaos          |
| **AI Operations** (9 agents)              | Done   | Model serving, evals, guardrails, cost, ranking     |

## Contributing

Everything is Markdown. Fork it, improve it, open a PR. Agents are system prompts. Skills are workflow docs. No build step.

See [CONTRIBUTING.md](CONTRIBUTING.md) to get started. The highest-leverage contributions right now:

- **Sharpen existing skills** — better steps, sharper output formats, fewer hallucinations
- **Build a new agent** — extend the roster with a domain not yet covered
- **Test on real codebases** — try `/apex-takeover` on a production repo and file what breaks

Tests run with `uv run pytest` from any agent's `scripts/` directory.

| Doc                                  | Covers                                               |
| ------------------------------------ | ---------------------------------------------------- |
| [Architecture](docs/architecture.md) | How the plugin system works                          |
| [Skill Guide](docs/skill-guide.md)   | Writing and improving skills                         |
| [Agent Guide](docs/agent-guide.md)   | Creating new agents                                  |
| [Naming Guide](docs/naming-guide.md) | Agent naming conventions                             |
| [Repomap](docs/repomap.md)           | Orientation map for this repo — indexes, known drift |

## Changelog

See [CHANGELOG.md](CHANGELOG.md) for full release history.

## Shoutouts

Tonone stands on the shoulders of giants. Big thanks to the plugins that shaped how this team thinks and works:

| Plugin              | What it brought                                                                                                                                                                                                                          |
| ------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **superpowers**     | Structured skill workflows, brainstorming loops, TDD discipline, and the worktree-native development model that Tonone runs on                                                                                                           |
| **impeccable**      | Design critique vocabulary and the polish-first mindset baked into Form and Draft                                                                                                                                                        |
| **frontend-design** | Frontend implementation patterns that Prism and Touch draw from                                                                                                                                                                          |
| **ui-ux-pro-max**   | 161 color palettes, 84 UI styles, 57 font pairings, 99 UX guidelines, and the BM25 design search engine now powering `lib/uiux`                                                                                                          |
| **caveman**         | The communication mode that cuts every response to its bones — no fluff, all signal                                                                                                                                                      |
| **open-design**     | 19 design skills and the I-Lang brief protocol that power `form-brief`, the hand-drawn wireframe mode in `draft-wireframe`, and the HTML radar report in `form-critique` — [nexu-io/open-design](https://github.com/nexu-io/open-design) |

## Privacy and data

Tonone is markdown prompts plus a few local hooks. It has no server, no account, and no telemetry. By default the only network request it makes is the update check.

| What                                                        | When                                                 | What leaves your machine                                                                                                                                                                                                                            |
| ----------------------------------------------------------- | ---------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Update check (`hooks/tonone-update-check.js`)               | Session start, at most once per 24 hours             | A plain GET for `https://raw.githubusercontent.com/tonone-ai/tonone/main/.claude-plugin/plugin.json`. Nothing about you or your project is sent.                                                                                                    |
| Skill gate decision layer (`hooks/tonone-skill-gate.js`)    | Only with `TONONE_GATE_JEV=1`                        | Project signals (dependency names, directory shape, package description) sent to TypeSafe (`api.typesafe.ai`) or OpenRouter, using your own API key. Without the flag the gate scores locally and makes no network call, even if a key is exported. |
| PR attribution (`hooks/tonone-pr-attribution.js`)           | On by default; `TONONE_PR_ATTRIBUTION=0` opts out    | After `gh pr create`, appends a one-line credit to that PR's description through your own `gh` login.                                                                                                                                               |
| Browser exploration (`lib/jev-ultrafast`, `/proof-explore`) | Only with `TONONE_JEV_ULTRAFAST=1` and your own keys | Descriptions of the pages it visits go to TypeSafe. Limited to `localhost` unless you add hosts.                                                                                                                                                    |

**Settings edits are on by default and announced.** The status bar (`~/.claude/settings.json`) and the skill gate (`.claude/settings.local.json`) turn themselves on at install; an existing `statusLine` is never replaced. The update check still asks before it updates anything. Opt out of any of them: `TONONE_STATUSLINE=0` (or `node hooks/tonone-statusline-setup.js --never`), `TONONE_GATE=off` (or `node hooks/tonone-skill-gate.js --never`), `TONONE_PR_ATTRIBUTION=0`, `TONONE_NO_UPDATE_CHECK=1`. Anything that sends data off your machine (`TONONE_GATE_JEV`, `TONONE_JEV_ULTRAFAST`) stays opt-in.

Local state lives in `~/.config/tonone/` (update cache, onboarding and star-prompt markers), `.claude/` in your project (skill-gate overrides, session agent list), and your temp directory. Delete those to reset. Skills themselves run inside Claude Code and follow its data handling.

## License

MIT. Fork it. Ship it. Use it anywhere. [LICENSE](LICENSE)

---

> README maintained automatically by [🐘 elephant](https://github.com/tonone-ai/elephant) — keep your docs in sync without the manual work.

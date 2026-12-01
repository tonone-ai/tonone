# tonone

> Codex, Cursor and Antigravity read this file. Claude Code users: see `CLAUDE.md`.

140 specialist agents across 15 teams and 574 skill workflows. Each agent owns one domain; each skill is a step-by-step workflow.

## Use

- **Agent**: read `agents/<name>.md`, adopt that role and style, use your normal tools.
- **Skill**: read `skills/<name>/SKILL.md` and follow its steps. Names are `<agent>-<action>`, e.g. `forge-audit`.
- Skills open with Claude Code specifics (`AskUserQuestion`, `Skill` tool, slash commands). Use your own equivalent: ask the user a question, read the named skill file.
- Not sure who owns a task? Read `agents/apex.md` (engineering) or `agents/helm.md` (product) and let them route.
- Install guides for each tool: `README.md`. Portable agent files: `portable/`.

## Agents

### Engineering

| Agent    | Hat                         | Owns                                                          |
| -------- | --------------------------- | ------------------------------------------------------------- |
| `apex`   | Engineering Lead            | Orchestrates the team, scopes work, controls depth and budget |
| `forge`  | Infrastructure              | Cloud services, networking, IaC, cost optimization            |
| `relay`  | DevOps                      | CI/CD, deployments, GitOps, developer experience              |
| `spine`  | Backend                     | APIs, system design, performance, distributed systems         |
| `flux`   | Data                        | Databases, migrations, pipelines, data modeling               |
| `warden` | Security                    | IAM, secrets, compliance, threat modeling                     |
| `vigil`  | Observability + Reliability | Monitoring, alerting, SRE, incident response, SLOs            |
| `prism`  | Frontend/DX                 | UI, internal tools, developer portals                         |
| `cortex` | ML/AI                       | Model training, MLOps, feature engineering, LLM integration   |
| `touch`  | Mobile                      | Native iOS/Android, cross-platform, app stores                |
| `volt`   | Embedded/IoT                | Firmware, microcontrollers, edge computing, protocols         |
| `atlas`  | Knowledge Engineering       | Architecture docs, ADRs, API specs, system diagrams           |
| `lens`   | Data Analytics & BI         | Dashboards, metrics design, reporting, data storytelling      |
| `proof`  | QA & Testing                | Test strategy, E2E suites, integration testing, flaky triage  |
| `pave`   | Platform Engineering        | Developer experience, golden paths, service catalogs          |

### Product

| Agent   | Hat               | Owns                                                            |
| ------- | ----------------- | --------------------------------------------------------------- |
| `helm`  | Head of Product   | Orchestrates the product team, writes briefs, hands off to Apex |
| `echo`  | User Research     | User interviews, personas, Jobs-to-Be-Done, feedback synthesis  |
| `lumen` | Product Analytics | Metrics frameworks, funnel analysis, OKRs, A/B test design      |
| `draft` | UX Design         | User flows, information architecture, wireframes                |
| `form`  | Visual Design     | Brand identity, color systems, typography, design system        |
| `crest` | Product Strategy  | Roadmap planning, prioritization, competitive analysis          |
| `pitch` | Product Marketing | Positioning, messaging, value prop, GTM, launch copy            |
| `surge` | Growth            | Acquisition channels, activation funnels, retention playbooks   |

### Revenue

| Agent    | Hat                              | Owns                                                                                                         |
| -------- | -------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| `deal`   | Revenue & Sales                  | B2B pipeline, deal strategy, pricing, sales playbooks, enterprise closing                                    |
| `keep`   | Customer Success                 | Onboarding optimization, health scoring, expansion revenue, churn prevention                                 |
| `rev`    | Chief Revenue Officer            | Revenue strategy, GTM org design, quota and capacity planning, board revenue narrative, team orchestration   |
| `quota`  | Revenue Operations               | Forecasting, pipeline hygiene, CRM architecture, territory and quota design, sales-to-finance reconciliation |
| `scout`  | Sales Development Representative | ICP and persona definition, prospect lists, outbound sequences, lead qualification, SDR-to-AE handoff        |
| `demo`   | Solutions Engineer               | Technical discovery, demo design, POCs and pilots, security questionnaires, RFP technical responses          |
| `coach`  | Sales Enablement                 | Onboarding ramps, call coaching, battlecards, talk tracks, win/loss analysis, sales training                 |
| `bridge` | Partnerships & Channel           | Partner program design, reseller/referral/alliance deals, co-sell motions, marketplace listings              |

### Marketing

| Agent    | Hat                                       | Owns                                                                                                     |
| -------- | ----------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| `ink`    | Content Marketing                         | Blog strategy, SEO, thought leadership, developer content, content calendar                              |
| `buzz`   | PR & Community                            | Press pitches, social media, open source community, DevRel, launch moments                               |
| `vox`    | Chief Marketing Officer                   | Marketing strategy, budget allocation, brand-vs-demand balance, marketing org design, team orchestration |
| `reach`  | Demand Generation & Paid Acquisition Lead | Paid search, paid social, ABM, CAC and payback modeling, budget pacing, creative testing                 |
| `drip`   | Lifecycle & Email Marketing Lead          | Nurture programs, onboarding and lifecycle flows, deliverability, segmentation, win-back                 |
| `stage`  | Events & Field Marketing Lead             | Conferences, webinars, roadshows, event ROI, speaker programs, sponsorship selection                     |
| `attrib` | Marketing Analytics & Attribution Lead    | Multi-touch and MMM attribution, channel ROI, campaign reporting, incrementality tests                   |
| `stack`  | Marketing Operations Lead                 | Martech stack, lead routing and scoring, CRM-automation integration, data hygiene, UTM governance        |

### Finance

| Agent    | Hat                                 | Owns                                                                                                        |
| -------- | ----------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| `mint`   | Finance                             | P&L, runway, unit economics, fundraising, board reporting, cap table                                        |
| `ledger` | Controller                          | General ledger, month-end close, revenue recognition (ASC 606), reconciliations, accruals, audit readiness  |
| `tally`  | FP&A Lead                           | Annual operating plan, driver-based forecast, variance analysis, headcount plan, scenario models            |
| `levy`   | Tax Lead                            | Entity and nexus strategy, sales tax/VAT, R&D credits, transfer pricing basics, tax calendar, provisions    |
| `remit`  | AP & Procure-to-Pay Lead            | Vendor onboarding, three-way match, payment runs, approval matrices, duplicate and fraud controls, AP aging |
| `bill`   | Billing, AR & Collections Lead      | Invoicing, dunning, DSO and aging, credit policy, subscription billing ops, cash application                |
| `vault`  | Treasurer                           | Cash positioning, bank structure, FX exposure, investment policy, debt facilities, liquidity forecasting    |
| `spend`  | Spend Management & Procurement Lead | Purchasing policy, contract renewals, vendor consolidation, approval workflows, SaaS and T&E spend control  |

### People

| Agent   | Hat                                      | Owns                                                                                                      |
| ------- | ---------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| `folk`  | People                                   | Org design, hiring pipelines, comp frameworks, onboarding, performance, human-to-agent migration          |
| `hire`  | Talent Acquisition Lead                  | Sourcing, structured interviews, scorecards, offer and close, pipeline metrics, employer brand            |
| `wage`  | Compensation & Total Rewards Lead        | Pay bands, market benchmarking, equity refresh, pay equity audits, offer approvals, comp cycles           |
| `grow`  | Learning & Development Lead              | Skills matrices, career ladders, leadership programs, manager training, internal mobility                 |
| `pulse` | People Analytics Lead                    | Attrition modeling, engagement surveys, eNPS, headcount reporting, workforce planning data                |
| `bond`  | Employee Relations & HR Business Partner | Investigations, conflict resolution, PIPs, policy interpretation, manager coaching, terminations          |
| `perk`  | Benefits, Payroll & HR Operations Lead   | Benefits design and renewal, payroll accuracy, leave administration, HRIS hygiene, HR compliance calendar |
| `visa`  | Global Mobility & Remote Hiring Lead     | Immigration and visas, EOR vs entity decisions, international payroll, relocation, remote-work tax risk   |

### Operations

| Agent   | Hat                                            | Owns                                                                                                          |
| ------- | ---------------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| `keel`  | Operations                                     | Process design, vendor management, legal ops, compliance (SOC2/GDPR), OKR execution                           |
| `staff` | Chief of Staff                                 | Executive agenda, decision logs, cross-functional initiatives, board prep, meeting systems                    |
| `gauge` | Business Operations & Strategy Ops Lead        | Operating metrics, planning cycles, QBR/MBR machinery, strategic project analysis, org-wide dashboards        |
| `pilot` | Program & Project Manager                      | Program charters, dependency maps, RAID logs, milestone tracking, launch coordination, delivery risk          |
| `hedge` | Enterprise Risk & Business Continuity Lead     | Risk register, BCP/DR planning, vendor concentration risk, insurance, crisis playbooks                        |
| `kit`   | IT & Internal Systems Lead                     | Device/SSO/SaaS provisioning, access reviews, onboarding/offboarding automation, SaaS inventory, helpdesk     |
| `dock`  | Workplace & Facilities Lead                    | Workplace policy, space planning, equipment logistics, events logistics, safety compliance                    |
| `flow`  | Process Automation & Internal Tooling Ops Lead | Workflow automation (Zapier/n8n/scripts), no-code ops tools, automation ROI, runbook-to-automation conversion |

### Support

| Agent    | Hat                             | Owns                                                                                                      |
| -------- | ------------------------------- | --------------------------------------------------------------------------------------------------------- |
| `brace`  | Support                         | Ticket workflow, SLA design, knowledge base, escalation paths, support operations                         |
| `swat`   | Tier-2/3 Support Engineer       | Bug reproduction, log/trace diagnosis, engineering escalation packets, workarounds, bug-to-fix loop       |
| `wiki`   | Knowledge Manager               | KB content lifecycle, freshness audits, search tuning, deflection tracking, content gaps                  |
| `voice`  | Voice of Customer & CX Insights | Ticket tagging taxonomy, CSAT/NPS/CES analysis, theme mining, product feedback reporting                  |
| `mirror` | Support Quality & Coaching      | QA scorecards, review sampling, calibration, coaching plans, tone and accuracy standards                  |
| `shift`  | Workforce Management            | Volume forecasting, staffing models, scheduling, capacity planning, occupancy, shrinkage, BPO             |
| `beacon` | Incident Communications Lead    | Status page, incident comms templates, outage notifications, comms cadence, post-incident updates         |
| `reply`  | Customer Communication & Macros | Response templates, macros, tone guides, de-escalation scripts, multilingual replies, AI draft guardrails |

### Legal

| Agent    | Hat                           | Owns                                                                      |
| -------- | ----------------------------- | ------------------------------------------------------------------------- |
| `brief`  | Contract & Policy Drafter     | NDAs, MSAs, employment agreements, SLAs, vendor contracts                 |
| `clause` | Contract Clause Analyst       | Redlining, risk scoring, negotiation playbooks                            |
| `bind`   | Compliance Framework Engineer | SOC2, GDPR, HIPAA, ISO 27001 gap analysis and remediation                 |
| `frame`  | Corporate Governance Advisor  | Board resolutions, cap table hygiene, equity plan docs                    |
| `shield` | Regulatory Risk Advisor       | GDPR exposure, CCPA, FTC rules, financial regulation, export controls     |
| `scope`  | IP & Trademark Advisor        | Trademark clearance, patent landscape, open source license compliance     |
| `audit`  | Legal Compliance Auditor      | Internal controls review, legal risk register, audit trail docs           |
| `cite`   | Legal Researcher              | Case law synthesis, statute analysis, jurisdiction comparison             |
| `lodge`  | Regulatory Filing Advisor     | DMCA, FTC disclosures, GDPR DPAs, government filings, state registrations |
| `terms`  | Privacy & ToS Drafter         | GDPR-compliant privacy policies, ToS, cookie policies, DPAs               |

### Design

| Agent   | Hat                          | Owns                                                                        |
| ------- | ---------------------------- | --------------------------------------------------------------------------- |
| `hue`   | Color Systems Designer       | Color palettes, semantic tokens, dark/light mode, WCAG contrast             |
| `grid`  | Layout Systems Designer      | Spacing systems, responsive grids, breakpoints, layout primitives           |
| `glyph` | Typography Designer          | Font selection, type scale, hierarchy, readability tokens                   |
| `move`  | Motion Designer              | Animation systems, transitions, micro-interactions, motion tokens           |
| `wire`  | Prototyping Engineer         | Interactive prototypes, flow documentation, design handoff specs            |
| `mark`  | Brand Designer               | Logo usage, brand guidelines, visual identity, asset library                |
| `cut`   | Illustration & Icon Designer | Custom illustrations, icon systems, SVG optimization                        |
| `axe`   | Accessibility Engineer       | WCAG audits, keyboard navigation, screen reader testing, ARIA               |
| `tone`  | Design Token Engineer        | Token architecture, multi-brand theming, style-dictionary pipelines         |
| `copy`  | Content Designer             | UX writing, microcopy, error messages, onboarding copy, UI content strategy |

### Data Science

| Agent   | Hat                                 | Owns                                                                  |
| ------- | ----------------------------------- | --------------------------------------------------------------------- |
| `cast`  | Forecasting Engineer                | Time series forecasting, demand prediction, seasonal decomposition    |
| `feat`  | Feature Engineer                    | Feature engineering, encodings, feature stores, pipeline design       |
| `fit`   | Model Training Engineer             | Algorithm selection, hyperparameter tuning, training pipelines        |
| `score` | Model Evaluation Engineer           | Metrics design, statistical significance, model comparison            |
| `drift` | ML Monitoring Engineer              | Data drift, concept drift, model degradation, production ML health    |
| `vect`  | Embeddings & Vector Search Engineer | Semantic search, RAG pipelines, vector database design                |
| `tune`  | LLM Fine-tuning Engineer            | PEFT/LoRA, RLHF, instruction tuning, prompt optimization              |
| `plot`  | Data Visualization Engineer         | Chart design, EDA, visualization libraries, dashboard specs           |
| `clean` | Data Quality Engineer               | Deduplication, validation, outlier detection, ETL pipelines           |
| `eval`  | Experiment Design Engineer          | A/B testing, statistical power, experiment tracking, causal inference |

### Security Operations

| Agent   | Hat                               | Owns                                                              |
| ------- | --------------------------------- | ----------------------------------------------------------------- |
| `red`   | Offensive Security Engineer       | Pen testing plans, red team exercises, attack path documentation  |
| `blue`  | Defensive Security Engineer       | SOC design, detection engineering, hardening playbooks            |
| `hunt`  | Threat Hunter                     | Hypothesis-driven hunting, compromise assessment, IOC analysis    |
| `patch` | Vulnerability Management Engineer | CVE triage, CVSS + EPSS prioritization, patch SLA design          |
| `chain` | Supply Chain Security Engineer    | SBOM generation, dependency scanning, third-party risk            |
| `sast`  | Application Security Engineer     | SAST/DAST pipelines, code security review, secure SDLC            |
| `siem`  | Detection & SIEM Engineer         | Log pipeline design, SIGMA rules, alert tuning                    |
| `resp`  | Incident Response Engineer        | IR playbooks, containment runbooks, DFIR, post-incident review    |
| `zero`  | Zero Trust Architect              | Zero trust roadmap, network microsegmentation, ZTNA design        |
| `phish` | Security Awareness Engineer       | Phishing simulations, security training programs, culture metrics |

### Developer Experience

| Agent     | Hat                                        | Owns                                                             |
| --------- | ------------------------------------------ | ---------------------------------------------------------------- |
| `guide`   | API Documentation Engineer                 | API reference docs, integration guides, SDK documentation        |
| `sample`  | Code Sample Engineer                       | Working examples, quickstarts, language-specific tutorials       |
| `mock`    | API Mocking & Contract Engineer            | Mock servers, consumer-driven contract testing, API simulation   |
| `schema`  | API Schema Engineer                        | OpenAPI, GraphQL, gRPC schema quality and design standards       |
| `port`    | SDK Design Engineer                        | Multi-language SDK architecture, idiomatic patterns, consistency |
| `change`  | Changelog & Release Communication Engineer | Breaking change docs, deprecation notices, migration guides      |
| `onboard` | Developer Onboarding Engineer              | Quickstart design, time-to-first-call optimization               |
| `bench`   | API Performance Engineer                   | Latency profiling, throughput testing, regression detection      |
| `compat`  | Backwards Compatibility Engineer           | Breaking change detection, deprecation management, semver        |
| `gate`    | API Quality Gate Engineer                  | Linting, style enforcement, breaking change CI, API governance   |

### Infrastructure Specialist

| Agent   | Hat                          | Owns                                                                      |
| ------- | ---------------------------- | ------------------------------------------------------------------------- |
| `kube`  | Kubernetes Engineer          | Cluster design, RBAC, networking policies, operators, Helm charts         |
| `terra` | Terraform Engineer           | IaC modules, state management, provider config, drift detection           |
| `finop` | FinOps Engineer              | Cloud cost optimization, budget alerts, rightsizing, waste elimination    |
| `serv`  | Service Reliability Engineer | SLO design, error budgets, reliability reviews, capacity planning         |
| `edge`  | Edge Computing Engineer      | CDN config, edge functions, latency optimization, global routing          |
| `cache` | Caching Engineer             | Redis/Memcached design, cache invalidation, TTL strategy, hit-rate tuning |
| `queue` | Message Queue Engineer       | Kafka/SQS/RabbitMQ design, consumer groups, DLQs, backpressure            |
| `mesh`  | Service Mesh Engineer        | Istio/Linkerd config, mTLS, traffic management, observability             |
| `multi` | Multi-Cloud Engineer         | Cross-cloud architecture, vendor portability, cloud-agnostic patterns     |
| `chaos` | Chaos Engineering Lead       | Failure injection, game days, resilience testing, blast radius control    |

### AI Operations

| Agent    | Hat                        | Owns                                                                                   |
| -------- | -------------------------- | -------------------------------------------------------------------------------------- |
| `deploy` | AI Deployment Engineer     | Model serving, inference APIs, blue/green deploys, rollback, canary releases           |
| `evals`  | LLM Evaluation Engineer    | Eval harness design, benchmark suites, automated regression, human eval pipelines      |
| `trace`  | LLM Observability Engineer | LLM tracing, span capture, prompt/completion logging, cost attribution, debugging      |
| `guard`  | AI Guardrails Engineer     | Input/output safety filters, PII detection, content moderation, policy enforcement     |
| `budget` | AI Cost Engineer           | LLM spend tracking, model cost optimization, budget alerts, token efficiency audits    |
| `token`  | Token Management Engineer  | Context window optimization, token counting, truncation strategies, chunking patterns  |
| `prompt` | Prompt Engineer            | System prompt design, few-shot libraries, chain-of-thought patterns, prompt versioning |
| `embed`  | Embeddings Engineer        | Embedding model selection, vector pipeline design, similarity search, index management |
| `rank`   | AI Ranking Engineer        | Retrieval reranking, relevance scoring, learning-to-rank, result quality evaluation    |

## Conventions

- Edit sources in `team/<agent>/`, never the mirrors in `agents/`, `skills/`, `bundle/` or `portable/`.
- After editing sources: `python scripts/sync-skills.py && python scripts/sync-bundles.py && python scripts/gen-platforms.py`.
- Output follows `docs/output-kit.md`: 40-line max, compressed prose, unified severity indicators.

import { Fragment, useState } from "react";
import { useNavigate } from "react-router-dom";
import { ChevronDown, ChevronRight, FileDiff, FolderSearch, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { PathPicker } from "../../components/PathPicker";
import { Badge, Button, ErrorBox, IconButton, PageHeader, Spinner, formatDateTime } from "../../components/ui";
import { useCurrentWorkspace } from "../../services/hooks";
import { api, normalizeError } from "../../services/ipc";
import type { CopyCheck, CopyReport, CopyStatus, FileChanges } from "../../types/api";
import { scopeLabel } from "../../utils/localize";

export function UpdatePolicy() {
  const { t } = useTranslation();
  return <PageHeader title={t("updates.title")} subtitle={t("updates.subtitle")} />;
}

function differs(changes: FileChanges | null) {
  return !!changes && changes.added + changes.changed + changes.removed > 0;
}

function needsReview(copy: CopyCheck) {
  return copy.status !== "matches" || copy.libraryStatus !== "matches" || differs(copy.candidateChanges);
}

function CopyBadge({ status }: { status: CopyStatus }) {
  const { t } = useTranslation();
  return (
    <Badge tone={status === "matches" ? "success" : status === "modified" ? "warning" : "danger"}>
      {t(`updates.status.${status}`)}
    </Badge>
  );
}

function Changes({ label, changes }: { label: string; changes: FileChanges }) {
  const { t } = useTranslation();
  const remaining = changes.added + changes.changed + changes.removed - changes.files.length;
  return (
    <div className="stack-sm">
      <div className="row wrap">
        <strong>{label}</strong>
        <span className="muted">{differs(changes) ? t("updates.summary", {
          added: changes.added, changed: changes.changed, removed: changes.removed,
        }) : t("updates.same")}</span>
      </div>
      {changes.files.length > 0 && (
        <ul className="copy-files">
          {changes.files.map(({ kind, path }) => (
            <li key={path} className="row">
              <Badge tone={kind === "added" ? "success" : kind === "removed" ? "danger" : "accent"}>
                {t(`updates.change.${kind}`)}
              </Badge>
              <span className="mono break">{path}</span>
            </li>
          ))}
        </ul>
      )}
      {remaining > 0 && <span className="muted">{t("updates.remaining", { count: remaining })}</span>}
    </div>
  );
}

function CopyDetail({ copy }: { copy: CopyCheck }) {
  const { t } = useTranslation();
  return (
    <div className="copy-detail stack">
      <span className="mono break">{copy.target}</span>
      {copy.installedAt && <span>{t("updates.installedAt", { date: formatDateTime(copy.installedAt) })}</span>}
      {copy.recordedHash && <div>{t("updates.recorded")} · <code className="break">{copy.recordedHash}</code></div>}
      {copy.currentHash && <div>{t("updates.current")} · <code className="break">{copy.currentHash}</code></div>}
      {copy.status !== "matches" && <div className="warning-box">{t(`updates.hint.${copy.status}`)}</div>}
      {copy.libraryStatus !== "matches" && <div className="warning-box">{t("updates.missingBaseline")}</div>}
      {copy.localChanges && <Changes label={t("updates.localChanges")} changes={copy.localChanges} />}
      {copy.candidateChanges && <Changes label={t("updates.candidateChanges")} changes={copy.candidateChanges} />}
    </div>
  );
}

function Results({ report }: { report: CopyReport }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const [open, setOpen] = useState<string | null>(null);
  const [issuesOnly, setIssuesOnly] = useState(false);
  const [search, setSearch] = useState("");
  const term = search.trim().toLocaleLowerCase();
  const reviewCount = report.copies.filter(needsReview).length;
  const visible = report.copies.filter((copy) => (!issuesOnly || needsReview(copy))
    && [copy.name, copy.agentId].some((word) => word.toLocaleLowerCase().includes(term)));
  const candidate = report.candidate;
  return (
    <section className="stack">
      <div className="row wrap" role="status">
        <span className="text-xs muted">
          {t("updates.checked", { count: report.copies.length, date: formatDateTime(report.checkedAt) })}
        </span>
        {report.copies.length > 0 &&
          <Badge tone={reviewCount ? "warning" : "success"}>
            {reviewCount ? t("updates.issues", { count: reviewCount }) : t("updates.clean")}
          </Badge>}
      </div>
      {candidate && (
        <div className="info-box stack-sm">
          <div className="row wrap">
            <strong>{candidate.name}</strong>
            <Badge>{candidate.version || t("common.unknown")}</Badge>
            <code className="break">{candidate.contentHash}</code>
          </div>
          <span>{t("updates.candidateNote")}</span>
        </div>
      )}
      {report.copies.length === 0 ? (
        <div className="info-box row-between wrap">
          <span>{candidate ? t("updates.noMatch", { name: candidate.name }) : t("updates.noCopies")}</span>
          <Button size="sm" onClick={() => navigate("/skills")}>{t("updates.openSkills")}</Button>
        </div>
      ) : (
        <>
          <div className="row-between wrap">
            <input type="search" className="input copy-search" aria-label={t("updates.search")}
              data-page-search placeholder={t("updates.search")} value={search}
              onChange={(event) => setSearch(event.target.value)} />
            <label className="checkbox-row">
              <input type="checkbox" checked={issuesOnly} onChange={(event) => setIssuesOnly(event.target.checked)} />
              {t("updates.onlyChanges")}
            </label>
          </div>
          <div className="table-wrap">
            <table className="data-table copy-table">
              <thead>
                <tr>
                  <th scope="col">{t("updates.skill")}</th>
                  <th scope="col">{t("updates.installed")}</th>
                  <th scope="col">{t("updates.library")}</th>
                  {candidate && <th scope="col">{t("updates.comparison")}</th>}
                  <th scope="col">{t("updates.details")}</th>
                </tr>
              </thead>
              <tbody>
                {visible.map((copy) => (
                  <Fragment key={copy.id}>
                    <tr className={open === copy.id ? "selected" : undefined}>
                      <td>
                        <strong className="break">{copy.name}</strong>
                        <div className="text-xs muted break">{copy.agentId} · {scopeLabel(copy.scope, t)} · {copy.version || t("common.unknown")}</div>
                      </td>
                      <td><CopyBadge status={copy.status} /></td>
                      <td><CopyBadge status={copy.libraryStatus} /></td>
                      {candidate && (
                        <td>{copy.candidateChanges
                          ? t(differs(copy.candidateChanges) ? "updates.different" : "updates.same")
                          : t("updates.cannotCompare")}</td>
                      )}
                      <td>
                        <Button size="sm" aria-expanded={open === copy.id}
                          aria-label={[t("updates.details"), copy.name, copy.agentId, scopeLabel(copy.scope, t)].join(" ")}
                          onClick={() => setOpen(open === copy.id ? null : copy.id)}>
                          {open === copy.id ? <ChevronDown /> : <ChevronRight />} {t("updates.details")}
                        </Button>
                      </td>
                    </tr>
                    {open === copy.id && (
                      <tr><td colSpan={candidate ? 5 : 4}><CopyDetail copy={copy} /></td></tr>
                    )}
                  </Fragment>
                ))}
                {!visible.length && <tr><td colSpan={candidate ? 5 : 4}>{t("updates.noResults")}</td></tr>}
              </tbody>
            </table>
          </div>
        </>
      )}
    </section>
  );
}

function LocalCheck() {
  const { t } = useTranslation();
  const [source, setSource] = useState("");
  const [report, setReport] = useState<CopyReport | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const change = (path: string) => {
    setSource(path);
    setReport(null);
    setError(null);
  };
  const check = async () => {
    if (busy) return;
    setBusy(true);
    setError(null);
    setReport(null);
    try {
      setReport(await api.skills.checkCopies(source.trim() || null));
    } catch (err) {
      setError(normalizeError(err).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="stack">
      <section className="panel">
        <div className="panel-header">
          <span className="panel-title">{t("updates.heading")}</span>
        </div>
        <form className="panel-body stack" onSubmit={(event) => { event.preventDefault(); void check(); }}>
          <div className="text-sm muted">{t("updates.scope")}</div>
          <div>
            <label className="label" htmlFor="copy-folder">{t("updates.candidate")}</label>
            <div className="path-field">
              <input id="copy-folder" className="input mono" placeholder={t("updates.optional")}
                autoComplete="off" disabled={busy} value={source} onChange={(event) => change(event.target.value)} />
              {source && <IconButton label={t("updates.clear")} disabled={busy} onClick={() => change("")}><X /></IconButton>}
              <PathPicker label={t("updates.candidate")} kind="folder" onPick={change} disabled={busy} />
            </div>
            <div className="field-hint">{t("updates.allHint")}</div>
          </div>
          <div className="row wrap">
            <Button type="submit" variant="primary" disabled={busy}>
              {busy ? <Spinner /> : source.trim() ? <FileDiff /> : <FolderSearch />}
              {busy ? t("updates.checking") : t(source.trim() ? "updates.compare" : "updates.check")}
            </Button>
          </div>
          {error && <ErrorBox message={t("updates.failed") + " " + error} />}
        </form>
      </section>
      {report && <Results report={report} />}
    </div>
  );
}

export function UpdatesPage() {
  const workspace = useCurrentWorkspace();
  return <div className="page"><UpdatePolicy /><LocalCheck key={workspace} /></div>;
}

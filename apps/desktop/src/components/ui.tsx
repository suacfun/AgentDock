import type { ButtonHTMLAttributes, ReactNode } from "react";
import * as Dialog from "@radix-ui/react-dialog";
import { AlertTriangle, CheckCircle2, Info, X, XCircle } from "lucide-react";
import clsx from "clsx";
import { useTranslation } from "react-i18next";
import type { OperationPlan, PlannedChange, SecurityFinding, Severity } from "../types/api";
import { summaryLabel } from "../utils/localize";

type ButtonVariant = "default" | "primary" | "ghost" | "danger" | "dangerSolid";

interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: "sm" | "md";
}

export function Button({ variant = "default", size = "md", className, type = "button", ...props }: ButtonProps) {
  return (
    <button
      type={type}
      className={clsx(
        "btn",
        variant === "primary" && "btn-primary",
        variant === "ghost" && "btn-ghost",
        variant === "danger" && "btn-danger",
        variant === "dangerSolid" && "btn-danger-solid",
        size === "sm" && "btn-sm",
        className,
      )}
      {...props}
    />
  );
}

interface IconButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  label: string;
}

export function IconButton({ label, className, type = "button", ...props }: IconButtonProps) {
  return <button type={type} aria-label={label} title={label} className={clsx("icon-button", className)} {...props} />;
}

export type BadgeTone = "neutral" | "accent" | "success" | "warning" | "danger" | "muted";

export function Badge({
  children,
  tone = "neutral",
  title,
}: {
  children: ReactNode;
  tone?: BadgeTone;
  title?: string;
}) {
  return (
    <span
      title={title}
      className={clsx(
        "badge",
        tone === "accent" && "badge-accent",
        tone === "success" && "badge-success",
        tone === "warning" && "badge-warning",
        tone === "danger" && "badge-danger",
        tone === "muted" && "badge-muted",
      )}
    >
      {children}
    </span>
  );
}

export function Spinner({ large = false }: { large?: boolean }) {
  return <span aria-hidden className={clsx("spinner", large && "spinner-lg")} />;
}

export function PageHeader({
  title,
  subtitle,
  actions,
}: {
  title: string;
  subtitle?: string;
  actions?: ReactNode;
}) {
  return (
    <header className="page-header">
      <div>
        <h1 className="page-title">{title}</h1>
        {subtitle ? <p className="page-subtitle">{subtitle}</p> : null}
      </div>
      {actions ? <div className="page-actions">{actions}</div> : null}
    </header>
  );
}

export function LoadingBlock({ label }: { label?: string }) {
  const { t } = useTranslation();
  return (
    <div className="loading-block" role="status">
      <Spinner />
      <span>{label ?? t("common.loading")}</span>
    </div>
  );
}

export function ErrorBox({ message }: { message: string }) {
  return (
    <div className="error-box" role="alert">
      <span className="alert-symbol">!</span>
      {message}
    </div>
  );
}

export function EmptyState({
  icon,
  title,
  children,
}: {
  icon?: ReactNode;
  title?: string;
  children?: ReactNode;
}) {
  return (
    <div className="empty-state">
      {icon}
      {title ? <div className="empty-state-title">{title}</div> : null}
      {children ? <div>{children}</div> : null}
    </div>
  );
}

export function severityTone(severity: Severity): BadgeTone {
  switch (severity) {
    case "critical":
    case "high":
      return "danger";
    case "medium":
      return "warning";
    case "low":
      return "accent";
    default:
      return "muted";
  }
}

export function SeverityBadge({ severity }: { severity: Severity }) {
  const { t } = useTranslation();
  return <Badge tone={severityTone(severity)}>{t(`security.severity.${severity}`)}</Badge>;
}

export function FindingList({ findings, emptyLabel }: { findings: SecurityFinding[]; emptyLabel?: string }) {
  const { t } = useTranslation();
  if (findings.length === 0) {
    return <div className="info-box">{emptyLabel ?? t("security.noFindings")}</div>;
  }
  return (
    <div className="stack-sm">
      {findings.map((finding, index) => (
        <div className="info-box" key={`${finding.ruleId}-${index}-${finding.lineNumber ?? 0}`}>
          <div className="row wrap">
            <SeverityBadge severity={finding.severity} />
            <span className="mono">{finding.ruleId}</span>
            <span className="muted break">
              {finding.filePath}
              {finding.lineNumber ? `:${finding.lineNumber}` : ""}
            </span>
          </div>
          <div className="text-sm break" style={{ marginTop: 6 }}>
            {finding.explanation}
          </div>
          <div className="text-xs muted break" style={{ marginTop: 4 }}>
            {finding.evidence}
          </div>
        </div>
      ))}
    </div>
  );
}

interface ModalProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: string;
  description?: string;
  children: ReactNode;
  footer?: ReactNode;
  wide?: boolean;
}

export function Modal({ open, onOpenChange, title, description, children, footer, wide = false }: ModalProps) {
  const { t } = useTranslation();
  return (
    <Dialog.Root open={open} onOpenChange={onOpenChange}>
      <Dialog.Portal>
        <Dialog.Overlay className="modal-overlay" />
        <Dialog.Content className={clsx("modal-content", wide && "modal-wide")}>
          <div className="modal-header">
            <div>
              <Dialog.Title className="modal-title">{title}</Dialog.Title>
              <Dialog.Description className={description ? "modal-description" : "sr-only"}>
                {description ?? title}
              </Dialog.Description>
            </div>
            <Dialog.Close asChild>
              <IconButton label={t("common.close")}>
                <X />
              </IconButton>
            </Dialog.Close>
          </div>
          <div className="modal-body">{children}</div>
          {footer ? <div className="modal-footer">{footer}</div> : null}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

export function ConfirmDialog({
  open,
  title,
  description,
  confirmLabel,
  danger = false,
  busy = false,
  onConfirm,
  onClose,
}: {
  open: boolean;
  title: string;
  description: string;
  confirmLabel?: string;
  danger?: boolean;
  busy?: boolean;
  onConfirm: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  return (
    <Modal
      open={open}
      onOpenChange={(value) => {
        if (!value) onClose();
      }}
      title={title}
      description={description}
      footer={
        <>
          <Button onClick={onClose} disabled={busy}>
            {t("common.cancel")}
          </Button>
          <Button variant={danger ? "dangerSolid" : "primary"} onClick={onConfirm} disabled={busy}>
            {busy ? <Spinner /> : null}
            {confirmLabel ?? t("common.confirm")}
          </Button>
        </>
      }
    >
      <div className="info-box">
        <AlertTriangle size={14} style={{ display: "inline", marginRight: 6, verticalAlign: "-2px" }} />
        {description}
      </div>
    </Modal>
  );
}

function ChangeBlock({ change }: { change: PlannedChange }) {
  const { t } = useTranslation();
  return (
    <div className="info-box">
      <div className="row wrap">
        <Badge
          tone={change.action === "delete" ? "danger" : change.action === "create" ? "success" : "warning"}
        >
          {t(`planReview.action.${change.action}`)}
        </Badge>
        <span className="mono break grow">{change.path}</span>
        <span className="muted text-xs nowrap">{formatBytes(change.size)}</span>
      </div>
      {change.sensitive ? <div className="text-xs text-warning" style={{ marginTop: 4 }}>{t("planReview.sensitive")}</div> : null}
      {change.diff ? (
        <pre className="diff-block">{truncate(change.diff, 4200)}</pre>
      ) : (
        <div className="text-xs muted" style={{ marginTop: 5 }}>{t("planReview.noDiff")}</div>
      )}
    </div>
  );
}

export function PlanReviewDialog({
  open,
  plans,
  busy,
  onCancel,
  onConfirm,
}: {
  open: boolean;
  plans: OperationPlan[];
  busy: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const { t } = useTranslation();
  const blocked = plans.some((plan) => plan.securityReport?.blocked);
  return (
    <Modal
      open={open}
      wide
      onOpenChange={(value) => {
        if (!value && !busy) onCancel();
      }}
      title={t("planReview.title")}
      description={t("planReview.subtitle")}
      footer={
        <>
          <Button onClick={onCancel} disabled={busy}>
            {t("planReview.discard")}
          </Button>
          <Button variant="primary" onClick={onConfirm} disabled={busy || blocked}>
            {busy ? <Spinner /> : <CheckCircle2 />}
            {busy ? t("planReview.applying") : t("planReview.apply")}
          </Button>
        </>
      }
    >
      <div className="stack">
        {plans.length > 1 ? <div className="info-box">{t("planReview.planCount", { count: plans.length })}</div> : null}
        {plans.map((plan) => (
          <section key={plan.id}>
            <div className="row-between" style={{ marginBottom: 8 }}>
              <div className="row wrap">
                <strong>{summaryLabel(plan.summary, t)}</strong>
                <Badge>{plan.agentIds.join(", ") || "—"}</Badge>
              </div>
              <span className="muted text-xs nowrap">{new Date(plan.expiresAt).toLocaleString()}</span>
            </div>
            {plan.warnings.length > 0 ? (
              <div className="warning-box" style={{ marginBottom: 8 }}>
                <strong>{t("planReview.warnings")}:</strong>
                <ul style={{ margin: "4px 0 0", paddingLeft: 18 }}>
                  {plan.warnings.map((warning, index) => (
                    <li key={index} className="break">{warning}</li>
                  ))}
                </ul>
              </div>
            ) : null}
            {plan.securityReport ? (
              <div className={clsx("info-box", plan.securityReport.blocked && "text-danger")} style={{ marginBottom: 8 }}>
                <div className="row wrap">
                  <strong>{t("planReview.security")}:</strong>
                  <span>
                    {t("planReview.securitySummary", {
                      count: plan.securityReport.findings.length,
                      version: plan.securityReport.rulesVersion,
                    })}
                  </span>
                  {plan.securityReport.blocked ? <Badge tone="danger">{t("planReview.blocked")}</Badge> : null}
                </div>
                {plan.securityReport.findings.length > 0 ? (
                  <div style={{ marginTop: 7 }}>
                    <FindingList findings={plan.securityReport.findings.slice(0, 5)} />
                  </div>
                ) : null}
              </div>
            ) : null}
            <div className="section-title">{t("planReview.changes")}</div>
            {plan.changes.length === 0 ? (
              <div className="info-box">{t("planReview.noChanges")}</div>
            ) : (
              <div className="stack-sm">
                {plan.changes.slice(0, 20).map((change) => (
                  <ChangeBlock key={`${change.path}-${change.action}`} change={change} />
                ))}
                {plan.changes.length > 20 ? (
                  <div className="text-xs muted">
                    {t("planReview.moreChanges", { count: plan.changes.length - 20 })}
                  </div>
                ) : null}
              </div>
            )}
          </section>
        ))}
      </div>
    </Modal>
  );
}

export function Notice({
  kind,
  children,
}: {
  kind: "info" | "warning" | "error";
  children: ReactNode;
}) {
  const Icon = kind === "warning" ? AlertTriangle : kind === "error" ? XCircle : Info;
  return (
    <div className={kind === "error" ? "error-box" : kind === "warning" ? "warning-box" : "info-box"}>
      <Icon size={13} style={{ display: "inline", marginRight: 5, verticalAlign: "-2px" }} />
      {children}
    </div>
  );
}

export function SuccessNote({ children }: { children: ReactNode }) {
  return (
    <div className="info-box" style={{ color: "var(--success)", borderColor: "rgba(67,181,129,.32)" }}>
      <CheckCircle2 size={13} style={{ display: "inline", marginRight: 5, verticalAlign: "-2px" }} />
      {children}
    </div>
  );
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MiB`;
}

export function truncate(text: string, max: number): string {
  if (text.length <= max) return text;
  return `${text.slice(0, max)}\n…`;
}

export function formatDateTime(value?: string | null): string {
  if (!value) return "—";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return date.toLocaleString();
}

export function truncateHash(value?: string | null, length = 14): string {
  if (!value) return "—";
  return value.length > length ? `${value.slice(0, length)}…` : value;
}

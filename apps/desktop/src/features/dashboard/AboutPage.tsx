import { useQuery } from "@tanstack/react-query";
import { ShieldCheck, Wrench } from "lucide-react";
import { useTranslation } from "react-i18next";
import { api } from "../../services/ipc";
import { queryKeys } from "../../services/hooks";
import { Badge, ErrorBox, LoadingBlock, PageHeader } from "../../components/ui";

export function AboutPage() {
  const { t } = useTranslation();
  const info = useQuery({ queryKey: queryKeys.appInfo, queryFn: api.appInfo, staleTime: 60_000 });

  return (
    <div className="page">
      <PageHeader title={t("about.title")} subtitle={t("about.description")} />
      {info.isLoading ? <LoadingBlock /> : null}
      {info.isError ? <ErrorBox message={String(info.error)} /> : null}
      {info.data ? (
        <div className="grid-2" style={{ alignItems: "start" }}>
          <section className="panel">
            <div className="panel-body">
              <div className="row" style={{ gap: 12, marginBottom: 12 }}>
                <span className="brand-mark" style={{ width: 44, height: 44, borderRadius: 10 }}>
                  <Wrench size={22} />
                </span>
                <div>
                  <div style={{ fontSize: 18, fontWeight: 650 }}>{info.data.name}</div>
                  <div className="muted">{t("about.tagline")}</div>
                </div>
              </div>
              <dl className="kv">
                <dt>{t("about.version")}</dt>
                <dd className="mono">{info.data.version}</dd>
                <dt>{t("about.dataDir")}</dt>
                <dd className="mono break">{info.data.dataDir}</dd>
                <dt>{t("about.network")}</dt>
                <dd>{info.data.networkPolicy}</dd>
                <dt>{t("about.builtWith")}</dt>
                <dd>{t("about.stack")}</dd>
              </dl>
              <div className="divider" />
              <div className="section-title">{t("about.license")}</div>
              <div className="warning-box">{info.data.licenseNote}</div>
              <div className="section-title" style={{ marginTop: 12 }}>
                {t("about.naming")}
              </div>
              <div className="warning-box">
                <ShieldCheck size={13} style={{ display: "inline", marginRight: 5, verticalAlign: "-2px" }} />
                {info.data.namingNote}
              </div>
            </div>
          </section>
          <section className="panel">
            <div className="panel-header">
              <span className="panel-title">{t("about.principles")}</span>
              <Badge>v0.1.0</Badge>
            </div>
            <div className="panel-body">
              <ul className="feature-list">
                <li>{t("about.principle1")}</li>
                <li>{t("about.principle2")}</li>
                <li>{t("about.principle3")}</li>
                <li>{t("about.principle4")}</li>
                <li>{t("about.principle5")}</li>
              </ul>
              <div className="divider" />
              <div className="section-title">{t("about.limitations")}</div>
              <ul className="feature-list">
                <li>{t("about.limitation1")}</li>
                <li>{t("about.limitation2")}</li>
                <li>{t("about.limitation3")}</li>
              </ul>
            </div>
          </section>
        </div>
      ) : null}
    </div>
  );
}

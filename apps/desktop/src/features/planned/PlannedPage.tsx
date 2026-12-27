import { Compass, RefreshCw } from "lucide-react";
import { useTranslation } from "react-i18next";
import { PageHeader, Badge } from "../../components/ui";

export function PlannedPage({ kind }: { kind: "discover" | "updates" }) {
  const { t } = useTranslation();
  const isDiscover = kind === "discover";
  const Icon = isDiscover ? Compass : RefreshCw;
  const title = isDiscover ? t("planned.discoverTitle") : t("planned.updatesTitle");
  const body = isDiscover ? t("planned.discoverBody") : t("planned.updatesBody");
  const points = isDiscover
    ? [t("planned.discoverPoint1"), t("planned.discoverPoint2"), t("planned.discoverPoint3")]
    : [t("planned.updatesPoint1"), t("planned.updatesPoint2"), t("planned.updatesPoint3")];

  return (
    <div className="page">
      <PageHeader title={title} subtitle={body} />
      <section className="panel planned-card">
        <div className="panel-body">
          <div className="planned-icon">
            <Icon size={20} />
          </div>
          <div className="row wrap">
            <Badge tone="warning">{t("planned.status")}</Badge>
          </div>
          <ul className="planned-list">
            {points.map((point) => (
              <li key={point}>{point}</li>
            ))}
          </ul>
          <div className="site-footer-note">{t("planned.notButton")}</div>
        </div>
      </section>
    </div>
  );
}

import { useState } from "react";
import { useNavigate } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { Code2, ExternalLink, GitFork, Search, Star } from "lucide-react";
import { useTranslation } from "react-i18next";
import { api, normalizeError } from "../../services/ipc";
import { useUiStore } from "../../stores/ui";
import {
  Badge,
  Button,
  EmptyState,
  ErrorBox,
  LoadingBlock,
  PageHeader,
  Spinner,
  formatDateTime,
} from "../../components/ui";

type GitHubSort = "best" | "stars" | "updated";

const PAGE_SIZE = 12;
const MAX_PAGE = 83;

export function GitHubDiscoverPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const pushToast = useUiStore((state) => state.pushToast);
  const [queryInput, setQueryInput] = useState("");
  const [submittedQuery, setSubmittedQuery] = useState("");
  const [sort, setSort] = useState<GitHubSort>("best");
  const [page, setPage] = useState(1);
  const [validationError, setValidationError] = useState<string | null>(null);

  const search = useQuery({
    queryKey: ["github-search", submittedQuery, sort, page],
    queryFn: () => api.github.search(submittedQuery, sort, page),
    enabled: submittedQuery.length > 0,
    retry: false,
  });

  const submit = () => {
    const query = queryInput.trim();
    if (!query) {
      setValidationError(t("githubSearch.queryRequired"));
      return;
    }
    setValidationError(null);
    setPage(1);
    setSubmittedQuery(query);
  };

  const changeSort = (value: GitHubSort) => {
    setSort(value);
    setPage(1);
  };

  const openRepository = async (url: string) => {
    try {
      await api.openExternalUrl(url);
    } catch (error) {
      pushToast({ kind: "error", title: t("errors.actionFailed"), message: normalizeError(error).message });
    }
  };

  const data = search.data;
  const totalPages = data ? Math.max(1, Math.min(MAX_PAGE, Math.ceil(data.totalCount / PAGE_SIZE))) : 1;
  const searchError = validationError ?? (search.isError ? normalizeError(search.error).message : null);

  return (
    <div className="page">
      <PageHeader title={t("githubSearch.title")} subtitle={t("githubSearch.subtitle")} />

      <form
        className="panel"
        style={{ marginBottom: 14 }}
        onSubmit={(event) => {
          event.preventDefault();
          submit();
        }}
      >
        <div className="panel-body">
          <div className="row wrap" style={{ alignItems: "flex-end" }}>
            <div className="field grow" style={{ marginBottom: 0, minWidth: 260 }}>
              <label className="label" htmlFor="github-search-input">{t("githubSearch.queryLabel")}</label>
              <input
                id="github-search-input"
                className="input"
                data-page-search
                value={queryInput}
                onChange={(event) => setQueryInput(event.target.value)}
                placeholder={t("githubSearch.placeholder")}
                autoComplete="off"
              />
            </div>
            <div className="field" style={{ marginBottom: 0, minWidth: 170 }}>
              <label className="label" htmlFor="github-search-sort">{t("githubSearch.sortLabel")}</label>
              <select
                id="github-search-sort"
                className="select"
                value={sort}
                onChange={(event) => changeSort(event.target.value as GitHubSort)}
              >
                <option value="best">{t("githubSearch.sortBest")}</option>
                <option value="stars">{t("githubSearch.sortStars")}</option>
                <option value="updated">{t("githubSearch.sortUpdated")}</option>
              </select>
            </div>
            <Button type="submit" variant="primary" disabled={search.isFetching}>
              {search.isFetching ? <Spinner /> : <Search />}
              {search.isFetching ? t("githubSearch.searching") : t("githubSearch.search")}
            </Button>
          </div>
          <div className="field-hint" style={{ marginTop: 8 }}>{t("githubSearch.rateLimit")}</div>
        </div>
      </form>

      {searchError ? <div style={{ marginBottom: 12 }}><ErrorBox message={searchError} /></div> : null}
      {!submittedQuery && !validationError ? (
        <EmptyState icon={<Search />}>{t("githubSearch.emptyPrompt")}</EmptyState>
      ) : null}
      {search.isLoading && submittedQuery ? <LoadingBlock /> : null}

      {data ? (
        <>
          <div className="row-between" style={{ marginBottom: 10 }}>
            <span className="text-sm muted">{t("githubSearch.total", { total: data.totalCount.toLocaleString() })}</span>
            <span className="text-xs muted">{t("githubSearch.pageInfo", { page: data.page, pages: totalPages })}</span>
          </div>
          {data.items.length === 0 ? (
            <EmptyState icon={<Code2 />}>{t("githubSearch.noResults")}</EmptyState>
          ) : (
            <div className="stack">
              {data.items.map((repo) => (
                <article className="panel" key={repo.id}>
                  <div className="panel-body">
                    <div className="row-between" style={{ alignItems: "flex-start" }}>
                      <div className="grow" style={{ minWidth: 0 }}>
                        <div className="row wrap" style={{ marginBottom: 6 }}>
                          <Code2 size={16} />
                          <strong className="break">{repo.fullName}</strong>
                          {repo.archived ? <Badge tone="warning">{t("githubSearch.archived")}</Badge> : null}
                        </div>
                        <p className="text-sm" style={{ margin: "0 0 10px" }}>{repo.description ?? "—"}</p>
                        <div className="tag-list">
                          <Badge><Star size={12} /> {repo.stars.toLocaleString()} {t("githubSearch.stars")}</Badge>
                          <Badge><GitFork size={12} /> {repo.forks.toLocaleString()} {t("githubSearch.forks")}</Badge>
                          {repo.language ? <Badge tone="accent">{repo.language}</Badge> : null}
                          {repo.license ? <Badge>{t("githubSearch.license")}: {repo.license}</Badge> : <Badge tone="muted">{t("githubSearch.noLicense")}</Badge>}
                          {repo.updatedAt ? (
                            <span className="text-xs muted">{t("githubSearch.updated", { date: formatDateTime(repo.updatedAt) })}</span>
                          ) : null}
                        </div>
                        {repo.topics.length > 0 ? (
                          <div className="row wrap" style={{ marginTop: 8 }}>
                            <span className="text-xs muted">{t("githubSearch.topics")}:</span>
                            {repo.topics.slice(0, 8).map((topic) => <Badge key={topic} tone="neutral">#{topic}</Badge>)}
                          </div>
                        ) : null}
                      </div>
                      <div className="stack-sm" style={{ alignItems: "flex-end", marginLeft: 14, flexShrink: 0 }}>
                        <Button
                          variant="primary"
                          size="sm"
                          onClick={() => navigate(`/skills?github=${encodeURIComponent(repo.htmlUrl)}`)}
                        >
                          {t("githubSearch.inspect")}
                        </Button>
                        <Button variant="ghost" size="sm" onClick={() => void openRepository(repo.htmlUrl)}>
                          <ExternalLink /> {t("githubSearch.openRepo")}
                        </Button>
                      </div>
                    </div>
                  </div>
                </article>
              ))}
            </div>
          )}
          {totalPages > 1 ? (
            <div className="row" style={{ justifyContent: "center", marginTop: 16 }}>
              <Button size="sm" disabled={page <= 1 || search.isFetching} onClick={() => setPage((value) => Math.max(1, value - 1))}>
                {t("githubSearch.previous")}
              </Button>
              <span className="text-sm muted">{t("githubSearch.pageInfo", { page, pages: totalPages })}</span>
              <Button size="sm" disabled={page >= totalPages || search.isFetching} onClick={() => setPage((value) => Math.min(totalPages, value + 1))}>
                {t("githubSearch.next")}
              </Button>
            </div>
          ) : null}
        </>
      ) : null}
    </div>
  );
}

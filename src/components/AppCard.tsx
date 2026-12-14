export type CatalogApp = {
  id: string;
  name: string;
  blurb: string;
  ipaPath: string;
  iconData: string | null;
  bundleId: string | null;
};

export const AppCard = ({
  app,
  installed,
  disabled,
  onInstall,
}: {
  app: CatalogApp;
  installed: boolean;
  disabled: boolean;
  onInstall: (app: CatalogApp) => void;
}) => (
  <div className="card app-card">
    {app.iconData && (
      <img className="app-card-icon" src={app.iconData} alt="" />
    )}
    <div className="app-card-text">
      <div className="app-card-name">{app.name}</div>
      <div className="app-card-blurb">{app.blurb}</div>
    </div>
    <button
      className="primary"
      disabled={disabled}
      onClick={() => onInstall(app)}
    >
      {installed ? "Reinstall" : "Install"}
    </button>
  </div>
);
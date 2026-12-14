import { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { openUrl } from "@tauri-apps/plugin-opener";
import license from "../../LICENSE?raw";
import notices from "../../THIRD-PARTY-NOTICES.md?raw";

const icon = "/elvane-port.png";
const SOURCE_URL = "https://github.com/nab138/iloader";

const panel: React.CSSProperties = {
  background: "var(--field)",
  border: "1px solid var(--hair)",
  borderRadius: "var(--r-m)",
  color: "var(--t2)",
  fontFamily: "var(--mono)",
  fontSize: 12,
  lineHeight: 1.5,
  margin: 0,
  maxHeight: 220,
  overflow: "auto",
  padding: 12,
  whiteSpace: "pre-wrap",
};

export const About = () => {
  const [version, setVersion] = useState("0.1.0");
  useEffect(() => {
    getVersion()
      .then(setVersion)
      .catch(() => {});
  }, []);

  return (
    <>
      <h1 className="page-title">About</h1>
      <section className="workspace-section">
        <div style={{ display: "flex", alignItems: "center", gap: 16 }}>
          <img src={icon} alt="" width={64} height={64} />
          <div>
            <div style={{ fontSize: 20, color: "var(--t1)" }}>
              Elvane Port {version}
            </div>
            <div style={{ color: "var(--t2)" }}>Made by Elvane Software</div>
          </div>
        </div>
        <p style={{ color: "var(--t2)" }}>
          Built on iloader by nab138.{" "}
          <a
            href={SOURCE_URL}
            onClick={(e) => {
              e.preventDefault();
              openUrl(SOURCE_URL);
            }}
          >
            {SOURCE_URL}
          </a>
        </p>
      </section>
      <section className="workspace-section">
        <p className="section-label">Licence</p>
        <pre style={panel}>{license}</pre>
      </section>
      <section className="workspace-section">
        <p className="section-label">Third-party licences</p>
        <pre style={panel}>{notices}</pre>
      </section>
    </>
  );
};

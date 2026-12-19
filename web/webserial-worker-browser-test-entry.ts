export { bindWorkerQualificationConnect } from "./worker-qualification-gesture";
export { acquireWorkerSerialLock } from "./webserial-worker-port";
export { SerialFailure } from "./worker-serial-errors";
import { runV2PageSerialConformance } from "./worker-v2-page.fixture";
import { runNoisePageSerialConformance } from "./worker-noise-page.fixture";
import { serialHarness } from "./worker-serial.test-support";
/** Browser conformance runs the production adapter through real Streams and WebCrypto. */
export async function runWorkerSerialBrowserConformance(): Promise<void> {
  const h = await serialHarness();
  await h.controller.requestPermission();
  const probe = await h.controller.transportProbe();
  if (Math.max(probe.requestPayloadBytes, probe.responsePayloadBytes) !== 65536)
    throw new Error("maximum frame was not exercised");
  const grant = await h.grant(
    await h.controller.prepareWorkerLeaseAuthorizationContext("start"),
  );
  if ((await h.controller.startLease(grant)).state !== "mining")
    throw new Error("signed Start failed");
  await h.advance(1000);
  const heartbeats = () => h.received.filter((frame) => frame.kind === "heartbeat").length;
  const beforeHide = heartbeats();
  await h.hide();
  await h.advance(3000);
  if (!h.counts().locked || h.counts().closed !== 0 || heartbeats() <= beforeHide)
    throw new Error("hidden page lost the session or stopped heartbeats");
  await h.leavePage();
  const atExit = heartbeats();
  await h.advance(3000);
  if (h.counts().locked || h.counts().closed !== 1 || heartbeats() !== atExit)
    throw new Error("page exit cleanup failed");
  h.show();
  let rejected = false;
  try {
    await h.controller.status();
  } catch {
    rejected = true;
  }
  if (!rejected) throw new Error("implicit resume allowed");
  // The simulator needs an explicit device-side heartbeat expiry before readmission.
  h.expireWork("connectivity_lost");
  await h.controller.requestPermission();
  await h.controller.close();
  await runNoisePageSerialConformance();
  await runV2PageSerialConformance();
}

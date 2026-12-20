import {expect, test} from "bun:test";
import {validTlsEndpoint} from "./tls-endpoint";

test("the signed endpoint supports a DNS certificate identity", () => {
  expect(validTlsEndpoint("stratum+ssl://regtest.bitaxe.brightbuildsllc.us:3334/")).toBeTrue();
});
test.each(["127.0.0.1:3333", "host:3333", "ABC.test:3333", "abc.test:01", "a..test:5", "a.test:65536", "user@a.test:5", "a.test:5/x"])("reject invalid TLS identity %s",host=>{
  expect(validTlsEndpoint("stratum+ssl://"+host+"/")).toBeFalse();
});

# syntax=docker/dockerfile:1
ARG GATEWAY_IMAGE=gateway-image-required
FROM ${GATEWAY_IMAGE} AS gateway

FROM python:3.13-slim-bookworm@sha256:f0fa218d5b06f9b9235024fa061cde2cb141f726de52134471053d2d9b5324a3 AS nitro-policy
# AWS signed 0.1.4274.0 ARM64 release. The archive and extracted generator
# hashes come from its verified SHA256SUM manifest.
ADD --checksum=sha256:b1b5d62260b0a56ab6c8d04a3fd92d97a44e74781f56d87bf6eec26d013c7907 https://d1uvmbvklg8rt.cloudfront.net/0.1.4274.0/aarch64/nitro-sandboxes-runtime.tar.gz /tmp/nitro-runtime.tar.gz
RUN tar -xzf /tmp/nitro-runtime.tar.gz -C /usr/local/bin eks-nitro-sandbox-genpolicy \
    && echo 'a2f70727ccad58feed020019c89d3d36e25b28993b09802419111c804d401863  /usr/local/bin/eks-nitro-sandbox-genpolicy' | sha256sum -c - \
    && /usr/local/bin/eks-nitro-sandbox-genpolicy --help > /dev/null

FROM python:3.13-slim-bookworm@sha256:f0fa218d5b06f9b9235024fa061cde2cb141f726de52134471053d2d9b5324a3
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1
ADD --checksum=sha256:90a6f1a7978a1b1b096dca6c57511ca48d3b8cf052f8e704baf358f34ea2f21b https://truststore.pki.rds.amazonaws.com/global/global-bundle.pem /etc/subtract-poc/rds-ca.pem
WORKDIR /app
COPY requirements.txt ./
RUN pip install --no-cache-dir --require-hashes -r requirements.txt \
    && chmod 0444 /etc/subtract-poc/rds-ca.pem
COPY --from=gateway /usr/local/bin/poc-gateway /usr/local/bin/poc-gateway
COPY --from=nitro-policy /usr/local/bin/eks-nitro-sandbox-genpolicy /usr/local/bin/eks-nitro-sandbox-genpolicy
COPY poc_controller/ poc_controller/
USER 65532:65532
ENTRYPOINT ["python", "-m", "poc_controller.main"]

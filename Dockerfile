FROM alpine:latest

ARG TZ=Asia/Jakarta
ARG APP_VERSION=0.1.7

ENV TZ=${TZ}

LABEL org.opencontainers.image.title="Hostsmith" \
      org.opencontainers.image.source="https://github.com/cumulus13/hostsmith"

# Hapus bash/procps/net-tools/iputils/nano/fish jika tidak butuh tool debugging
RUN apk add --no-cache \
      ca-certificates \
      tzdata \
      curl \
      bash \
      procps \
      net-tools \
      iputils \
      nano \
      fish \
  && if [ -f "/usr/share/zoneinfo/${TZ}" ]; then \
       ln -snf "/usr/share/zoneinfo/${TZ}" /etc/localtime \
       && echo "${TZ}" > /etc/timezone; \
     fi

WORKDIR /tmp

COPY hostsmith-${APP_VERSION}-x86_64-unknown-linux-musl.tar.gz /tmp/

RUN tar -zxvf "/tmp/hostsmith-${APP_VERSION}-x86_64-unknown-linux-musl.tar.gz" -C /tmp \
  && mkdir -p /var/lib/hostsmith /app \
  && cp -v "/tmp/hostsmith-${APP_VERSION}-x86_64-unknown-linux-musl/hostsmith" /usr/bin/hostsmith \
  && cp -v "/tmp/hostsmith-${APP_VERSION}-x86_64-unknown-linux-musl/hostsmithd" /usr/bin/hostsmithd \
  && chmod +x /usr/bin/hostsmith /usr/bin/hostsmithd \
  && rm -rf "/tmp/hostsmith-${APP_VERSION}-x86_64-unknown-linux-musl.tar.gz" "/tmp/hostsmith-${APP_VERSION}-x86_64-unknown-linux-musl"

WORKDIR /app

EXPOSE 8899/tcp

HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
  CMD ["curl", "-fsS", "-o", "/dev/null", "http://127.0.0.1:8899"]

ENTRYPOINT ["hostsmithd"]
CMD ["--data-dir", "/var/lib/hostsmith", "--bind", "0.0.0.0:8899"]
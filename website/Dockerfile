# Static build of the promo website, served by unprivileged nginx on :8080.
FROM --platform=$BUILDPLATFORM node:22-alpine AS build
WORKDIR /app
COPY package.json package-lock.json ./
RUN npm ci
COPY . .
RUN npm run build

FROM nginxinc/nginx-unprivileged:1.27-alpine
# Where /api/latest-release asks, and how long a good answer counts as fresh.
# Change them only to test the proxy.
ENV RELEASE_API_ORIGIN=https://api.github.com \
    RELEASE_CACHE_TTL=10m \
    NGINX_ENTRYPOINT_LOCAL_RESOLVERS=1 \
    NGINX_ENVSUBST_FILTER=^(NGINX_LOCAL_RESOLVERS|RELEASE_)
COPY deploy/nginx.conf /etc/nginx/templates/default.conf.template
COPY --chmod=755 deploy/16-resolver-fallback.envsh /docker-entrypoint.d/
COPY --from=build /app/dist /usr/share/nginx/html
EXPOSE 8080

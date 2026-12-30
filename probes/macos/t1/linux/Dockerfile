FROM eclipse-temurin:21-jdk-noble AS headers
FROM eclipse-temurin:21-jre-noble AS jre
FROM debian:bookworm-slim
COPY --from=jre /opt/java/openjdk /opt/java/openjdk
COPY --from=jre /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
RUN sed -i 's,http://,https://,g' /etc/apt/sources.list.d/debian.sources && apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -yqq --no-install-recommends xvfb xauth xdotool libgl1-mesa-dri libgl1 libxrandr2 libxcursor1 libxi6 libxinerama1 libxxf86vm1 libxtst6 libasound2 imagemagick fonts-dejavu-core >/dev/null
RUN apt-get update -qq && apt-get install -yqq --no-install-recommends python3-tk gcc libc6-dev libx11-dev >/dev/null
COPY --from=headers /opt/java/openjdk/include /include
ENV LIBGL_ALWAYS_SOFTWARE=1 ALSOFT_DRIVERS=null LP_NUM_THREADS=4
WORKDIR /game

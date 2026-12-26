ThisBuild / scalaVersion := "3.10.1"

lazy val api = project
  .in(file("."))
  .settings(
    Compile / run / fork := true,
    scalacOptions ++= Seq(
      "-deprecation",
      "-feature",
      "-unchecked",
      "-Wunused:all",
      "-Wvalue-discard",
      "-Wnonunit-statement",
      "-Werror"
    ),
    libraryDependencies += "dev.zio" %% "zio-http" % "3.12.0",
    libraryDependencies += "dev.zio" %% "zio-json" % "1.1.3",
    libraryDependencies += "com.auth0" % "java-jwt" % "4.6.2",
    libraryDependencies += "com.auth0" % "jwks-rsa" % "0.24.3",
    libraryDependencies += "com.google.cloud" % "google-cloud-firestore" % "3.55.0",
    libraryDependencies += "org.postgresql" % "postgresql" % "42.7.15",
    libraryDependencies += "dev.zio" %% "zio-test" % "2.1.27" % Test,
    libraryDependencies += "dev.zio" %% "zio-test-sbt" % "2.1.28" % Test
  )

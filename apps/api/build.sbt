ThisBuild / scalaVersion := "3.9.0"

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
    libraryDependencies += "dev.zio" %% "zio-test" % "2.1.27" % Test,
    libraryDependencies += "dev.zio" %% "zio-test-sbt" % "2.1.27" % Test
  )

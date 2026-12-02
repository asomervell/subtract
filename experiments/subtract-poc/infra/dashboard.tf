resource "aws_route53_zone" "poc" {
  name = local.domain
}

resource "aws_route53_record" "relay" {
  zone_id = aws_route53_zone.poc.zone_id
  name    = local.relay_host
  type    = "A"
  ttl     = 60
  records = [aws_eip.relay.public_ip]
}

resource "aws_acm_certificate" "dashboard" {
  count             = var.enable_public_endpoints ? 1 : 0
  domain_name       = local.domain
  validation_method = "DNS"

  lifecycle {
    create_before_destroy = true
  }
}

resource "aws_route53_record" "certificate_validation" {
  count   = var.enable_public_endpoints ? 1 : 0
  zone_id = aws_route53_zone.poc.zone_id
  name    = one(aws_acm_certificate.dashboard[0].domain_validation_options).resource_record_name
  type    = one(aws_acm_certificate.dashboard[0].domain_validation_options).resource_record_type
  records = [one(aws_acm_certificate.dashboard[0].domain_validation_options).resource_record_value]
  ttl     = 60
}

resource "aws_acm_certificate_validation" "dashboard" {
  count                   = var.enable_public_endpoints ? 1 : 0
  certificate_arn         = aws_acm_certificate.dashboard[0].arn
  validation_record_fqdns = [aws_route53_record.certificate_validation[0].fqdn]
}

resource "aws_cloudwatch_log_group" "dashboard" {
  name              = "/ecs/${local.project}/dashboard"
  retention_in_days = 14
}

resource "aws_ecs_cluster" "dashboard" {
  name = local.project

  setting {
    name  = "containerInsights"
    value = "disabled"
  }
}

locals {
  ecs_assume_role_policy = jsonencode({
    Version = "2012-10-17"
    Statement = [{
      Effect    = "Allow"
      Principal = { Service = "ecs-tasks.amazonaws.com" }
      Action    = "sts:AssumeRole"
      Condition = { StringEquals = { "aws:SourceAccount" = var.expected_account_id } }
    }]
  })

  dashboard_environment = merge(
    { APP_ENV = "production", APP_URL = "https://${local.domain}", SERVER_HOST = "0.0.0.0", SERVER_PORT = "8080" },
    var.dashboard_environment,
  )

  dashboard_configuration = toset(concat(
    keys(local.dashboard_environment),
    keys(var.dashboard_secret_parameters),
  ))

  dashboard_required = toset([
    "APP_KEY",
    "DATABASE_URL",
    "GOOGLE_CLIENT_ID",
    "GOOGLE_CLIENT_SECRET",
    "SUBTRACT_BETA_EMAILS",
  ])
}

resource "aws_iam_role" "dashboard_execution" {
  name               = "${local.project}-dashboard-execution"
  assume_role_policy = local.ecs_assume_role_policy
}

resource "aws_iam_role_policy" "dashboard_execution" {
  name = "pull-image-and-log"
  role = aws_iam_role.dashboard_execution.name
  policy = jsonencode({
    Version = "2012-10-17"
    Statement = [
      {
        Effect   = "Allow"
        Action   = "ecr:GetAuthorizationToken"
        Resource = "*"
      },
      {
        Effect   = "Allow"
        Action   = ["ecr:BatchCheckLayerAvailability", "ecr:GetDownloadUrlForLayer", "ecr:BatchGetImage"]
        Resource = aws_ecr_repository.images["dashboard"].arn
      },
      {
        Effect   = "Allow"
        Action   = ["logs:CreateLogStream", "logs:PutLogEvents"]
        Resource = "${aws_cloudwatch_log_group.dashboard.arn}:*"
      },
    ]
  })
}

resource "aws_iam_role_policy" "dashboard_secrets" {
  count = length(var.dashboard_secret_parameters) > 0 ? 1 : 0
  name  = "read-dashboard-task-parameters"
  role  = aws_iam_role.dashboard_execution.name
  policy = jsonencode({
    Version = "2012-10-17"
    Statement = [{
      Effect   = "Allow"
      Action   = ["ssm:GetParameters"]
      Resource = values(var.dashboard_secret_parameters)
    }]
  })
}

resource "aws_lb" "dashboard" {
  count                      = var.enable_public_endpoints ? 1 : 0
  name                       = "${local.project}-dashboard"
  internal                   = false
  load_balancer_type         = "application"
  subnets                    = values(aws_subnet.public)[*].id
  security_groups            = [aws_security_group.edge.id]
  drop_invalid_header_fields = true
}

resource "aws_lb_target_group" "dashboard" {
  count       = var.enable_public_endpoints ? 1 : 0
  name        = "${local.project}-dashboard"
  port        = 8080
  protocol    = "HTTP"
  target_type = "ip"
  vpc_id      = aws_vpc.poc.id

  health_check {
    path    = "/healthz"
    matcher = "200"
  }
}

resource "aws_lb_listener" "dashboard" {
  count             = var.enable_public_endpoints ? 1 : 0
  load_balancer_arn = aws_lb.dashboard[0].arn
  port              = 443
  protocol          = "HTTPS"
  ssl_policy        = "ELBSecurityPolicy-TLS13-1-2-2021-06"
  certificate_arn   = aws_acm_certificate_validation.dashboard[0].certificate_arn

  default_action {
    type             = "forward"
    target_group_arn = aws_lb_target_group.dashboard[0].arn
  }
}

resource "aws_route53_record" "dashboard" {
  count   = var.enable_public_endpoints ? 1 : 0
  zone_id = aws_route53_zone.poc.zone_id
  name    = local.domain
  type    = "A"

  alias {
    name                   = aws_lb.dashboard[0].dns_name
    zone_id                = aws_lb.dashboard[0].zone_id
    evaluate_target_health = true
  }
}

resource "aws_ecs_task_definition" "dashboard" {
  count                    = var.enable_public_endpoints ? 1 : 0
  family                   = "${local.project}-dashboard"
  network_mode             = "awsvpc"
  requires_compatibilities = ["FARGATE"]
  cpu                      = 512
  memory                   = 1024
  execution_role_arn       = aws_iam_role.dashboard_execution.arn

  runtime_platform {
    operating_system_family = "LINUX"
    cpu_architecture        = "ARM64"
  }

  container_definitions = jsonencode([{
    name      = "dashboard"
    image     = var.dashboard_image
    essential = true
    portMappings = [{
      containerPort = 8080
      protocol      = "tcp"
    }]
    environment = [
      for name, value in local.dashboard_environment : { name = name, value = value }
      if !contains(keys(var.dashboard_secret_parameters), name)
    ]
    secrets = [
      for name, value in var.dashboard_secret_parameters : { name = name, valueFrom = value }
    ]
    logConfiguration = {
      logDriver = "awslogs"
      options = {
        "awslogs-region"        = local.region
        "awslogs-group"         = aws_cloudwatch_log_group.dashboard.name
        "awslogs-stream-prefix" = "web"
      }
    }
  }])

  lifecycle {
    precondition {
      condition     = startswith(coalesce(var.dashboard_image, "missing"), "${aws_ecr_repository.images["dashboard"].repository_url}@sha256:")
      error_message = "Publish a pinned dashboard image to the POC account's dashboard ECR repository."
    }

    precondition {
      condition = (
        length(setsubtract(local.dashboard_required, local.dashboard_configuration)) == 0 &&
        alltrue([for name in ["APP_KEY", "DATABASE_URL", "GOOGLE_CLIENT_SECRET"] : contains(keys(var.dashboard_secret_parameters), name)]) &&
        alltrue([
          for arn in values(var.dashboard_secret_parameters) :
          startswith(arn, "arn:aws:ssm:us-west-1:${var.expected_account_id}:parameter/subtract-poc/")
        ])
      )
      error_message = "Supply the required dashboard configuration and keep credentials in this account's /subtract-poc/ SSM parameters."
    }

    precondition {
      condition = alltrue([
        for name in ["APP_KEY", "DATABASE_URL", "GOOGLE_CLIENT_SECRET", "STRIPE_TEST_SECRET_KEY", "STRIPE_TEST_WEBHOOK_SECRET"] :
        !contains(keys(var.dashboard_environment), name)
      ])
      error_message = "Dashboard credentials must not be passed as plaintext environment variables."
    }
  }
}

resource "aws_ecs_service" "dashboard" {
  count                             = var.enable_public_endpoints ? 1 : 0
  name                              = "dashboard"
  cluster                           = aws_ecs_cluster.dashboard.id
  task_definition                   = aws_ecs_task_definition.dashboard[0].arn
  launch_type                       = "FARGATE"
  desired_count                     = 1
  health_check_grace_period_seconds = 60
  wait_for_steady_state             = true
  propagate_tags                    = "SERVICE"
  enable_ecs_managed_tags           = true

  deployment_circuit_breaker {
    enable   = true
    rollback = true
  }

  network_configuration {
    subnets          = values(aws_subnet.private)[*].id
    security_groups  = [aws_security_group.dashboard.id]
    assign_public_ip = false
  }

  load_balancer {
    target_group_arn = aws_lb_target_group.dashboard[0].arn
    container_name   = "dashboard"
    container_port   = 8080
  }

  depends_on = [
    aws_lb_listener.dashboard,
    aws_iam_role_policy.dashboard_execution,
    aws_iam_role_policy.dashboard_secrets,
    aws_route_table_association.private,
  ]
}
